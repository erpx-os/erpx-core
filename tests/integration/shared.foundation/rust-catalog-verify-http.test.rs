use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use erpx_catalog::{
    Dependency, Ed25519Trust, FileStore, Manifest, Migration, ProductId, Registry, RegistryStore,
    Surface, TrustError, TrustPort, TrustSnapshot, TrustedEntry, Version, package_digest, sign,
};
use erpx_platform_composition::catalog_verify::{
    Fail, MAX_BODY, PATH, Verdict, load_trusted_policy, router, router_with_path,
    verify_product_files,
};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use tower::ServiceExt;

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
#[path = "../../support/rust-effective-authority.rs"]
mod bound_auth;
#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
#[path = "../../support/rust-postgres.rs"]
mod bound_pg;

const PACKAGE: &[u8] = b"example-kitchen-package-v1";
const PUBLISHER: &str = "Example Kitchen Ltd";
const OWNER: &str = "kitchen-team";
const PRODUCT: &str = "external.example.kitchen";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn fixture() -> (Ed25519KeyPair, Vec<u8>, Manifest) {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let bytes = pkcs8.as_ref().to_vec();
    let pair = Ed25519KeyPair::from_pkcs8(&bytes).unwrap();
    let mut manifest = Manifest {
        schema: 1,
        product_id: ProductId::new(PRODUCT).unwrap(),
        owner: OWNER.to_string(),
        publisher: PUBLISHER.to_string(),
        version: Version::new(1, 4, 0),
        digest: package_digest(PACKAGE),
        signature: None,
        provides_api_major: 3,
        requires_api_major_min: 2,
        surfaces: vec![Surface::Standalone, Surface::Shell, Surface::Window],
        permissions: vec!["kitchen.read".to_string(), "kitchen.write".to_string()],
        routes: vec!["/kitchen".to_string(), "/kitchen/orders".to_string()],
        entrypoint: "/kitchen".to_string(),
        depends_on: vec![Dependency {
            module: "pos".to_string(),
            min_version: Version::new(2, 0, 0),
        }],
        companies: vec!["acme".to_string()],
        migration: Migration {
            id: "kitchen-0001".to_string(),
            reversible: true,
        },
        default_workflow: None,
    };
    manifest.signature = Some(sign(&bytes, &manifest).unwrap());
    (pair, bytes, manifest)
}

fn entry(pair: &Ed25519KeyPair, revoked: bool, expires_at_unix: Option<u64>) -> Value {
    json!({
        "publisher": PUBLISHER,
        "owner": OWNER,
        "product_id": PRODUCT,
        "public_key_hex": hex::encode(pair.public_key().as_ref()),
        "revoked": revoked,
        "expires_at_unix": expires_at_unix,
    })
}

fn entry_roots(pair: &Ed25519KeyPair, roots: &[&str]) -> Value {
    let mut value = entry(pair, false, None);
    value["approved_module_roots"] = json!(roots);
    value
}

fn signed_roots(pkcs8: &[u8], manifest: &Manifest, roots: &[&str]) -> Manifest {
    let mut manifest = manifest.clone();
    manifest.depends_on = roots
        .iter()
        .map(|module| Dependency {
            module: module.to_string(),
            min_version: Version::new(1, 0, 0),
        })
        .collect();
    manifest.signature = None;
    manifest.signature = Some(sign(pkcs8, &manifest).unwrap());
    manifest
}

fn check(manifest: &Manifest, trust_path: &Path) -> Result<Manifest, String> {
    let (manifest_path, _manifest) = manifest_file(manifest);
    let (package_path, _package) = package_file(PACKAGE);
    verify_product_files(PRODUCT, &manifest_path, &package_path, trust_path)
}

fn trusted(pair: &Ed25519KeyPair, revoked: bool, expires_at_unix: Option<u64>) -> TrustedEntry {
    let mut entry = TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        &hex::encode(pair.public_key().as_ref()),
    )
    .unwrap();
    if revoked {
        entry = entry.revoked();
    }
    if let Some(expires_at) = expires_at_unix {
        entry = entry.expires_at(expires_at);
    }
    entry
}

fn config(
    entries: Value,
    issued_at_unix: u64,
    max_age_secs: u64,
) -> (PathBuf, tempfile::NamedTempFile) {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        file.path(),
        json!({
            "issued_at_unix": issued_at_unix,
            "max_age_secs": max_age_secs,
            "entries": entries,
        })
        .to_string(),
    )
    .unwrap();
    (file.path().to_path_buf(), file)
}

fn fresh(entries: Value) -> (PathBuf, tempfile::NamedTempFile) {
    config(entries, now().saturating_sub(60), 3600)
}

fn body(manifest: &Manifest, package: &[u8]) -> Value {
    json!({
        "manifest": serde_json::to_value(manifest).unwrap(),
        "package_b64": STANDARD.encode(package),
    })
}

async fn send(app: Router, body: Value) -> (StatusCode, Value) {
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(PATH)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_048_576).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn denied(status: StatusCode, value: &Value) {
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "CATALOG_VERIFY_LEGACY_UNAVAILABLE");
    assert!(value.get("verdict").is_none());
}

#[tokio::test]
async fn legacy_router_denies_valid_signed_package() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
    let (status, value) = send(router(), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_revoked_entry() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, true, None)]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_expired_entry() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, Some(now().saturating_sub(1)))]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_changed_package() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let (status, value) = send(
        router_with_path(path),
        body(&manifest, b"example-kitchen-package-v2"),
    )
    .await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_tampered_manifest() {
    let (pair, _pkcs8, mut manifest) = fixture();
    manifest.entrypoint = "/kitchen/orders".to_string();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_without_pinned_entry() {
    let (_pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_unsupported_schema() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let mut value = body(&manifest, PACKAGE);
    value["manifest"]["schema"] = json!(2);
    let (status, response) = send(router_with_path(path), value).await;
    denied(status, &response);
}

#[tokio::test]
async fn legacy_router_denies_stale_snapshot() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = config(
        json!([entry(&pair, false, None)]),
        now().saturating_sub(7200),
        3600,
    );
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_missing_trust_config() {
    let (_pair, _pkcs8, manifest) = fixture();
    let path = std::env::temp_dir().join("erpx-catalog-trust-config-missing.json");
    let _ = std::fs::remove_file(&path);
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_malformed_trust_config() {
    let (_pair, _pkcs8, manifest) = fixture();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), "not json").unwrap();
    let (status, value) = send(
        router_with_path(file.path().to_path_buf()),
        body(&manifest, PACKAGE),
    )
    .await;
    denied(status, &value);
}

#[tokio::test]
async fn legacy_router_denies_oversize_body() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let package = vec![b'x'; MAX_BODY];
    let (status, value) = send(router_with_path(path), body(&manifest, &package)).await;
    denied(status, &value);
}

fn manifest_file(manifest: &Manifest) -> (PathBuf, tempfile::NamedTempFile) {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), serde_json::to_string(manifest).unwrap()).unwrap();
    (file.path().to_path_buf(), file)
}

fn package_file(package: &[u8]) -> (PathBuf, tempfile::NamedTempFile) {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), package).unwrap();
    (file.path().to_path_buf(), file)
}

#[test]
fn verify_product_files_accepts_signed_package() {
    let (pair, _pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([entry(&pair, false, None)]));
    let (manifest_path, _manifest) = manifest_file(&manifest);
    let (package_path, _package) = package_file(PACKAGE);
    let verified = verify_product_files(PRODUCT, &manifest_path, &package_path, &trust_path)
        .expect("signed package");
    assert_eq!(verified.product_id.to_string(), PRODUCT);
    assert_eq!(verified.publisher, PUBLISHER);
    assert_eq!(verified.version.to_string(), "1.4.0");
}

#[test]
fn verify_product_files_rejects_digest_mismatch() {
    let (pair, _pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([entry(&pair, false, None)]));
    let (manifest_path, _manifest) = manifest_file(&manifest);
    let (package_path, _package) = package_file(b"example-kitchen-package-v2");
    assert_eq!(
        verify_product_files(PRODUCT, &manifest_path, &package_path, &trust_path)
            .expect_err("digest mismatch"),
        "PRODUCT_DIGEST_MISMATCH"
    );
}

#[test]
fn verify_product_files_rejects_product_mismatch() {
    let (pair, _pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([entry(&pair, false, None)]));
    let (manifest_path, _manifest) = manifest_file(&manifest);
    let (package_path, _package) = package_file(PACKAGE);
    assert_eq!(
        verify_product_files(
            "external.example.other",
            &manifest_path,
            &package_path,
            &trust_path
        )
        .expect_err("product mismatch"),
        "PRODUCT_MISMATCH"
    );
}

#[test]
fn verify_product_files_rejects_revoked_signer() {
    let (pair, _pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([entry(&pair, true, None)]));
    let (manifest_path, _manifest) = manifest_file(&manifest);
    let (package_path, _package) = package_file(PACKAGE);
    assert_eq!(
        verify_product_files(PRODUCT, &manifest_path, &package_path, &trust_path)
            .expect_err("revoked signer"),
        "PRODUCT_REVOKED"
    );
}

#[test]
fn verify_product_files_rejects_unknown_signer() {
    let (_pair, _pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([]));
    let (manifest_path, _manifest) = manifest_file(&manifest);
    let (package_path, _package) = package_file(PACKAGE);
    assert_eq!(
        verify_product_files(PRODUCT, &manifest_path, &package_path, &trust_path)
            .expect_err("unknown signer"),
        "PRODUCT_UNKNOWN"
    );
}

#[test]
fn verify_product_files_rejects_tampered_manifest() {
    let (pair, _pkcs8, mut manifest) = fixture();
    manifest.entrypoint = "/kitchen/orders".to_string();
    let (trust_path, _trust) = fresh(json!([entry(&pair, false, None)]));
    let (manifest_path, _manifest) = manifest_file(&manifest);
    let (package_path, _package) = package_file(PACKAGE);
    assert_eq!(
        verify_product_files(PRODUCT, &manifest_path, &package_path, &trust_path)
            .expect_err("tampered manifest"),
        "PRODUCT_BAD_SIGNATURE"
    );
}

#[test]
fn verify_product_files_rejects_unsigned_manifest() {
    let (pair, _pkcs8, mut manifest) = fixture();
    manifest.signature = None;
    let (trust_path, _trust) = fresh(json!([entry(&pair, false, None)]));
    let (manifest_path, _manifest) = manifest_file(&manifest);
    let (package_path, _package) = package_file(PACKAGE);
    assert_eq!(
        verify_product_files(PRODUCT, &manifest_path, &package_path, &trust_path)
            .expect_err("unsigned manifest"),
        "PRODUCT_UNSIGNED"
    );
}

#[test]
fn verify_product_files_accepts_exact_approved_roots() {
    let (pair, _pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([
        entry_roots(&pair, &["pos"]),
        entry_roots(&pair, &["pos"]),
    ]));
    assert!(check(&manifest, &trust_path).is_ok());
}

#[test]
fn verify_product_files_accepts_approved_roots_in_any_order() {
    let (pair, pkcs8, manifest) = fixture();
    let signed = signed_roots(&pkcs8, &manifest, &["pos", "finance"]);
    let (trust_path, _trust) = fresh(json!([entry_roots(&pair, &["finance", "pos"])]));
    assert!(check(&signed, &trust_path).is_ok());
}

#[test]
fn verify_product_files_rejects_signed_unapproved_root() {
    let (pair, pkcs8, manifest) = fixture();
    let signed = signed_roots(&pkcs8, &manifest, &["finance"]);
    let (trust_path, _trust) = fresh(json!([entry_roots(&pair, &["pos"])]));
    assert_eq!(
        check(&signed, &trust_path).expect_err("unapproved root"),
        "PRODUCT_UNAPPROVED_MODULE"
    );
}

#[test]
fn verify_product_files_rejects_extra_root_beyond_approved_set() {
    let (pair, pkcs8, manifest) = fixture();
    let signed = signed_roots(&pkcs8, &manifest, &["pos", "finance"]);
    let (trust_path, _trust) = fresh(json!([entry_roots(&pair, &["pos"])]));
    assert_eq!(
        check(&signed, &trust_path).expect_err("extra root"),
        "PRODUCT_UNAPPROVED_MODULE"
    );
}

#[test]
fn verify_product_files_rejects_missing_approved_root() {
    let (pair, pkcs8, manifest) = fixture();
    let signed = signed_roots(&pkcs8, &manifest, &[]);
    let (trust_path, _trust) = fresh(json!([entry_roots(&pair, &["pos"])]));
    assert_eq!(
        check(&signed, &trust_path).expect_err("missing root"),
        "PRODUCT_UNAPPROVED_MODULE"
    );
}

#[test]
fn verify_product_files_empty_approved_roots_requires_no_dependencies() {
    let (pair, pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([entry_roots(&pair, &[])]));
    let signed = signed_roots(&pkcs8, &manifest, &[]);
    assert!(check(&signed, &trust_path).is_ok());
    assert_eq!(
        check(&manifest, &trust_path).expect_err("declared root"),
        "PRODUCT_UNAPPROVED_MODULE"
    );
}

#[test]
fn trusted_policy_enforces_allowlist_without_rereading_config() {
    let (pair, pkcs8, manifest) = fixture();
    let (trust_path, _trust) = fresh(json!([entry_roots(&pair, &["pos"])]));
    let policy = load_trusted_policy(&trust_path).unwrap_or_else(|_| panic!("policy"));
    assert!(matches!(
        policy.verify(&manifest, PACKAGE),
        Ok(Verdict::Valid)
    ));
    assert!(matches!(
        policy.verify(&manifest, b"example-kitchen-package-v2"),
        Ok(Verdict::DigestMismatch)
    ));
    let unapproved = signed_roots(&pkcs8, &manifest, &["finance"]);
    assert!(matches!(
        policy.verify(&unapproved, PACKAGE),
        Ok(Verdict::UnapprovedModule)
    ));
    let product = ProductId::new(PRODUCT).unwrap();
    let expected: BTreeSet<String> = ["pos".to_string()].into_iter().collect();
    assert_eq!(
        policy.approved_roots(PUBLISHER, OWNER, &product),
        Some(&expected)
    );
    assert!(policy.trust().package(PACKAGE).verify(&manifest).is_ok());
}

#[test]
fn trusted_policy_loader_rejects_conflicting_approved_roots() {
    let (pair, _pkcs8, _manifest) = fixture();
    let (path, _file) = fresh(json!([
        entry_roots(&pair, &["pos"]),
        entry_roots(&pair, &["finance"]),
    ]));
    assert!(matches!(load_trusted_policy(&path), Err(Fail::Invalid)));
}

#[tokio::test]
async fn legacy_router_denies_even_with_approved_roots() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry_roots(&pair, &["pos"])]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);
}

#[tokio::test]
async fn trust_verdicts_install_and_open_shell_after_reload() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = config(json!([entry(&pair, false, None)]), now(), 3600);
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    denied(status, &value);

    let at = now();
    let auth = Ed25519Trust::new(vec![trusted(&pair, false, None)], at);
    assert_eq!(
        auth.package(PACKAGE).verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
    assert_eq!(
        auth.package(b"example-kitchen-package-v2")
            .verify(&manifest),
        Err(TrustError::DigestMismatch)
    );
    let mut tampered = manifest.clone();
    tampered.entrypoint = "/kitchen/orders".to_string();
    assert!(matches!(
        auth.package(PACKAGE).verify(&tampered),
        Err(TrustError::UnknownSigner(_))
    ));
    let mut unsupported = manifest.clone();
    unsupported.schema = 2;
    assert!(matches!(
        auth.package(PACKAGE).verify(&unsupported),
        Err(TrustError::UnknownSigner(_))
    ));
    let revoked = Ed25519Trust::new(vec![trusted(&pair, true, None)], at);
    assert_eq!(
        revoked.package(PACKAGE).verify(&manifest),
        Err(TrustError::Revoked)
    );
    let expired = Ed25519Trust::new(vec![trusted(&pair, false, Some(at.saturating_sub(1)))], at);
    assert_eq!(
        expired.package(PACKAGE).verify(&manifest),
        Err(TrustError::Expired)
    );
    let unpinned = Ed25519Trust::new(vec![], at);
    assert!(matches!(
        unpinned.package(PACKAGE).verify(&manifest),
        Err(TrustError::UnknownSigner(_))
    ));
    assert!(matches!(
        Ed25519Trust::from_snapshot(
            TrustSnapshot::new(
                vec![trusted(&pair, false, None)],
                at.saturating_sub(7200),
                3600,
            ),
            at,
        ),
        Err(TrustError::Expired)
    ));

    let product = ProductId::new(PRODUCT).unwrap();
    let mut registry = Registry::new(3);
    registry.add_module("pos", Version::new(2, 0, 0)).unwrap();
    registry.allow_permission("kitchen.read").unwrap();
    registry.allow_permission("kitchen.write").unwrap();
    let receipt = registry
        .install(
            &auth.package(PACKAGE),
            "install-kitchen-e2e",
            manifest.clone(),
        )
        .unwrap();
    assert_eq!(receipt.command_id, "install-kitchen-e2e");
    assert_eq!(receipt.product_id, product);
    assert_eq!(receipt.version, Version::new(1, 4, 0));
    assert_eq!(receipt.digest, package_digest(PACKAGE));
    registry.enable(&auth.package(PACKAGE), &product).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let store = FileStore::new(dir.path().join("registry.json"));
    store.save(&registry).unwrap();

    let loaded = store.load().unwrap().unwrap();
    assert_eq!(loaded.active_version(&product), Some(Version::new(1, 4, 0)));
    let granted: BTreeSet<String> = ["kitchen.read", "kitchen.write"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let grant = loaded
        .open(&product, Surface::Shell, &granted, Some("acme"))
        .unwrap();
    assert_eq!(grant.product_id, product);
    assert_eq!(grant.version, Version::new(1, 4, 0));
    assert_eq!(grant.route, "/kitchen");
    assert_eq!(grant.surface, Surface::Shell);
    assert!(loaded.visible(&product, &granted, Some("acme")));
    assert!(
        loaded
            .open(&product, Surface::Shell, &granted, Some("other"))
            .is_err()
    );
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
const BOUND_HOST: &str = "acme.example.test";

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
fn bound_wire() -> String {
    "ab".repeat(32)
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
fn bound_digest() -> String {
    use sha2::Digest;
    let mut hash = sha2::Sha256::new();
    hash.update(b"erpx-account-v1\0session\0");
    hash.update(bound_wire().as_bytes());
    hex::encode(hash.finalize())
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
fn bound_manifest(pkcs8: &[u8], manifest: &Manifest) -> Manifest {
    let mut manifest = manifest.clone();
    manifest.companies = vec!["company".to_string()];
    manifest.signature = None;
    manifest.signature = Some(sign(pkcs8, &manifest).unwrap());
    manifest
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
fn write_trust(path: &std::path::Path, entries: Value) {
    std::fs::write(
        path,
        json!({
            "issued_at_unix": now().saturating_sub(60),
            "max_age_secs": 3600,
            "entries": entries,
        })
        .to_string(),
    )
    .unwrap();
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
async fn send_bound(app: Router, cookie: Option<String>, body: Value) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(PATH)
        .header("host", BOUND_HOST)
        .header("content-type", "application/json")
        .header("x-erpx-requested-company", "company");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    let response = app
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_048_576).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
fn bound_verdict(status: StatusCode, value: &Value, verdict: &str) {
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], verdict);
    assert_eq!(value["product_id"], PRODUCT);
    assert_eq!(value["publisher"], PUBLISHER);
    assert_eq!(value["version"], "1.4.0");
    assert!(value.get("error").is_none());
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
#[tokio::test]
async fn bound_router_returns_verdict_envelope() {
    use erpx_identity_access_server::public::work_context::HoldingWorkContextInspector;
    use erpx_platform_composition::catalog_verify::{CatalogVerifyTarget, router_for_holdings};
    use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
    use erpx_platform_shared_server::public::HoldingId;
    use std::sync::Arc;
    bound_pg::with_database(2, |control| async move {
        bound_pg::with_database(3, move |holding| async move {
            let (authorizer, clock) = bound_auth::setup_with_permissions(
                &control,
                &holding,
                &["kitchen.read", "kitchen.write"],
            )
            .await;
            sqlx::query("UPDATE session SET token=$1 WHERE id='session'")
                .bind(bound_digest())
                .execute(control.raw())
                .await
                .unwrap();
            let inspector = Arc::new(
                HoldingWorkContextInspector::new(
                    control.clone(),
                    holding.clone(),
                    HoldingId::new("h001").unwrap(),
                    bound_auth::policy(),
                    clock,
                    bound_auth::holding_registry(),
                )
                .unwrap(),
            );
            let app = router_for_holdings(
                vec![CatalogVerifyTarget {
                    host: BOUND_HOST.to_string(),
                    holding_id: HoldingId::new("h001").unwrap(),
                    authorizer,
                    inspector,
                }],
                Arc::new(bound_auth::policy()),
                Arc::new(FinanceJournalReadScopeHeaders),
            )
            .unwrap();
            let trust_path = PathBuf::from(
                std::env::var("ERPX_CATALOG_TRUST_CONFIG")
                    .expect("ERPX_CATALOG_TRUST_CONFIG required for bound catalog tests"),
            );
            let (pair, pkcs8, raw) = fixture();
            let manifest = bound_manifest(&pkcs8, &raw);
            let cookie = format!("__Host-erpx-product={}", bound_wire());
            let (status, value) = send_bound(app.clone(), None, body(&manifest, PACKAGE)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert_eq!(value["error"]["code"], "UNAUTHENTICATED");
            assert!(value.get("verdict").is_none());
            write_trust(&trust_path, json!([entry(&pair, false, None)]));
            let (status, value) =
                send_bound(app.clone(), Some(cookie.clone()), body(&manifest, PACKAGE)).await;
            bound_verdict(status, &value, "valid");
            let (status, value) = send_bound(
                app.clone(),
                Some(cookie.clone()),
                body(&manifest, b"example-kitchen-package-v2"),
            )
            .await;
            bound_verdict(status, &value, "digest_mismatch");
            write_trust(&trust_path, json!([entry(&pair, true, None)]));
            let (status, value) =
                send_bound(app.clone(), Some(cookie.clone()), body(&manifest, PACKAGE)).await;
            bound_verdict(status, &value, "revoked");
            write_trust(
                &trust_path,
                json!([entry(&pair, false, Some(now().saturating_sub(1)))]),
            );
            let (status, value) = send_bound(app, Some(cookie), body(&manifest, PACKAGE)).await;
            bound_verdict(status, &value, "expired");
        })
        .await;
    })
    .await;
}

fn ephemeral_loopback() -> std::net::SocketAddr {
    loop {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        assert!(addr.ip().is_loopback());
        if matches!(
            addr.port(),
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080 | 3200..=3299
        ) {
            continue;
        }
        return addr;
    }
}

struct CliChild {
    child: std::process::Child,
    stderr: Option<std::process::ChildStderr>,
    reaped: bool,
}

impl CliChild {
    fn spawn(manifest: &Path, package: &Path, trust: &Path, listen: std::net::SocketAddr) -> Self {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_erpx-server"))
            .env_clear()
            .args(["product-api", "--product", PRODUCT, "--manifest"])
            .arg(manifest)
            .args(["--package"])
            .arg(package)
            .args(["--trust"])
            .arg(trust)
            .args(["--listen"])
            .arg(listen.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take();
        Self {
            child,
            stderr,
            reaped: false,
        }
    }

    fn try_wait(&mut self) -> Option<std::process::ExitStatus> {
        match self.child.try_wait() {
            Ok(Some(status)) => {
                self.reaped = true;
                Some(status)
            }
            Ok(None) => None,
            Err(error) => panic!("product-api CLI wait failed: {error}"),
        }
    }

    fn stderr_text(&mut self) -> String {
        use std::io::Read;
        let mut bytes = Vec::new();
        if let Some(stderr) = self.stderr.as_mut() {
            let _ = stderr.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    async fn wait_exit(&mut self) -> std::process::ExitStatus {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.try_wait() {
                return status;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "product-api CLI did not exit within 10s"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn stop(&mut self) -> (std::process::ExitStatus, String) {
        if !self.reaped {
            use nix::{sys::signal::Signal, unistd::Pid};
            let pid = i32::try_from(self.child.id()).unwrap();
            let _ = nix::sys::signal::kill(Pid::from_raw(pid), Signal::SIGTERM);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
            loop {
                if self.try_wait().is_some() {
                    break;
                }
                if tokio::time::Instant::now() >= deadline {
                    let _ = self.child.kill();
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        let status = match self.try_wait() {
            Some(status) => status,
            None => self.wait_exit().await,
        };
        let diagnostics = self.stderr_text();
        (status, diagnostics)
    }
}

impl Drop for CliChild {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

async fn loopback_get(addr: std::net::SocketAddr, path: &str) -> Result<(u16, Value), String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(addr)
            .await
            .map_err(|error| error.to_string())?;
        stream
            .write_all(
                format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        stream
            .take(32769)
            .read_to_end(&mut bytes)
            .await
            .map_err(|error| error.to_string())?;
        if bytes.len() > 32768 {
            Err::<(), String>("response too large".to_string())?;
        }
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| "missing status".to_string())?;
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        Ok::<(u16, Value), String>((
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
        ))
    };
    tokio::time::timeout(Duration::from_secs(10), exchange)
        .await
        .map_err(|_| "loopback request timed out".to_string())?
}

fn assert_scoped(modules: &Value) {
    assert_eq!(modules["data"]["productId"], PRODUCT);
    assert_eq!(modules["data"]["scope"], "signed-product");
    assert_eq!(modules["data"]["businessReady"], false);
    assert_eq!(modules["acceptance"], false);
    assert!(modules["data"].get("compiledModules").is_none());
    let ids: BTreeSet<&str> = modules["data"]["productModules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|module| module["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains("erpx-server-pos"), "{ids:?}");
    assert!(ids.contains("erpx-server-runtime"), "{ids:?}");
    assert!(!ids.contains("erpx-server-finance"), "{ids:?}");
    assert!(!ids.contains("erpx-server-workflow"), "{ids:?}");
    assert!(!ids.contains("erpx-server-legal"), "{ids:?}");
}

async fn wait_ready(child: &mut CliChild, addr: std::net::SocketAddr) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = child.try_wait() {
            panic!(
                "product-api CLI exited with {status} before becoming ready: {}",
                child.stderr_text()
            );
        }
        if let Ok((status, _)) = loopback_get(addr, "/api/health").await {
            if status == StatusCode::OK.as_u16() {
                return;
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "product-api CLI did not become ready within 15s on {addr}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn assert_serving(addr: std::net::SocketAddr) -> Value {
    let (status, health) = loopback_get(addr, "/api/health").await.expect("health");
    assert_eq!(status, StatusCode::OK.as_u16());
    assert_eq!(health["status"], "ok");
    assert_eq!(health["businessReady"], false);
    let (status, ready) = loopback_get(addr, "/api/ready").await.expect("ready");
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE.as_u16());
    assert_eq!(ready["error"]["code"], "RUST_MIGRATION_INCOMPLETE");
    assert_eq!(ready["acceptance"], false);
    let (status, modules) = loopback_get(addr, "/api/modules").await.expect("modules");
    assert_eq!(status, StatusCode::OK.as_u16());
    assert_scoped(&modules);
    for path in ["/api/modules/example", "/does-not-exist"] {
        let (status, _value) = loopback_get(addr, path).await.expect("404 probe");
        assert_eq!(status, StatusCode::NOT_FOUND.as_u16(), "{path}");
    }
    modules
}

#[tokio::test]
async fn signed_product_loopback_restart_keeps_scoped_routes_and_fails_closed() {
    let (pair, _pkcs8, manifest) = fixture();
    let (manifest_path, _manifest_file) = manifest_file(&manifest);
    let (package_path, _package_file) = package_file(PACKAGE);
    let (trust_path, _trust_file) = fresh(json!([entry_roots(&pair, &["pos"])]));
    let (unknown_path, _unknown_file) = fresh(json!([]));

    let failed_addr = ephemeral_loopback();
    let mut failed = CliChild::spawn(&manifest_path, &package_path, &unknown_path, failed_addr);
    let failed_status = failed.wait_exit().await;
    assert!(!failed_status.success());
    let failed_diagnostics = failed.stderr_text();
    assert!(
        failed_diagnostics.contains("PRODUCT_UNKNOWN"),
        "{failed_diagnostics}"
    );
    assert!(tokio::net::TcpStream::connect(failed_addr).await.is_err());
    drop(failed);

    let first_addr = ephemeral_loopback();
    let mut first = CliChild::spawn(&manifest_path, &package_path, &trust_path, first_addr);
    wait_ready(&mut first, first_addr).await;
    let modules = assert_serving(first_addr).await;
    let (first_status, first_diagnostics) = first.stop().await;
    assert!(first_status.success(), "{first_diagnostics}");
    assert!(
        first_diagnostics.contains(&format!("listening on {first_addr}")),
        "{first_diagnostics}"
    );
    assert!(tokio::net::TcpStream::connect(first_addr).await.is_err());
    drop(first);

    let second_addr = ephemeral_loopback();
    let mut second = CliChild::spawn(&manifest_path, &package_path, &trust_path, second_addr);
    wait_ready(&mut second, second_addr).await;
    assert_eq!(assert_serving(second_addr).await, modules);
    let (second_status, second_diagnostics) = second.stop().await;
    assert!(second_status.success(), "{second_diagnostics}");
    assert!(
        second_diagnostics.contains(&format!("listening on {second_addr}")),
        "{second_diagnostics}"
    );
    assert!(tokio::net::TcpStream::connect(second_addr).await.is_err());
    drop(second);
}
