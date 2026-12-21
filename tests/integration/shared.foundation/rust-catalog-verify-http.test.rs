use std::{
    collections::BTreeSet,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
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
use erpx_platform_composition::catalog_verify::{MAX_BODY, PATH, router, router_with_path};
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
