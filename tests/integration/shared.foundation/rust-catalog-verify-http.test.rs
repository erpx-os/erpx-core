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
    Surface, TrustedEntry, Version, package_digest, sign,
};
use erpx_platform_composition::catalog_verify::{MAX_BODY, PATH, router_with_path};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use tower::ServiceExt;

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

#[tokio::test]
async fn valid_signed_package_verifies() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], "valid");
    assert_eq!(value["product_id"], PRODUCT);
    assert_eq!(value["publisher"], PUBLISHER);
    assert_eq!(value["version"], "1.4.0");
}

#[tokio::test]
async fn revoked_entry_denies() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, true, None)]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], "revoked");
}

#[tokio::test]
async fn expired_entry_denies() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, Some(now().saturating_sub(1)))]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], "expired");
}

#[tokio::test]
async fn changed_package_is_digest_mismatch() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let (status, value) = send(
        router_with_path(path),
        body(&manifest, b"example-kitchen-package-v2"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], "digest_mismatch");
}

#[tokio::test]
async fn tampered_manifest_is_bad_signature() {
    let (pair, _pkcs8, mut manifest) = fixture();
    manifest.entrypoint = "/kitchen/orders".to_string();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], "bad_signature");
}

#[tokio::test]
async fn no_pinned_entry_is_unknown_signer() {
    let (_pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([]));
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], "unknown_signer");
}

#[tokio::test]
async fn unsupported_schema_is_invalid_manifest() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let mut value = body(&manifest, PACKAGE);
    value["manifest"]["schema"] = json!(2);
    let (status, response) = send(router_with_path(path), value).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["verdict"], "invalid_manifest");
}

#[tokio::test]
async fn stale_snapshot_is_unavailable() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = config(
        json!([entry(&pair, false, None)]),
        now().saturating_sub(7200),
        3600,
    );
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "TRUST_SNAPSHOT_STALE");
}

#[tokio::test]
async fn missing_trust_config_is_unavailable() {
    let (_pair, _pkcs8, manifest) = fixture();
    let path = std::env::temp_dir().join("erpx-catalog-trust-config-missing.json");
    let _ = std::fs::remove_file(&path);
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "TRUST_CONFIG_UNAVAILABLE");
}

#[tokio::test]
async fn malformed_trust_config_is_invalid() {
    let (_pair, _pkcs8, manifest) = fixture();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), "not json").unwrap();
    let (status, value) = send(
        router_with_path(file.path().to_path_buf()),
        body(&manifest, PACKAGE),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "TRUST_CONFIG_INVALID");
}

#[tokio::test]
async fn oversize_body_is_too_large() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = fresh(json!([entry(&pair, false, None)]));
    let package = vec![b'x'; MAX_BODY];
    let (status, value) = send(router_with_path(path), body(&manifest, &package)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(value["error"]["code"], "BODY_TOO_LARGE");
}

#[tokio::test]
async fn verified_package_installs_and_opens_shell_after_reload() {
    let (pair, _pkcs8, manifest) = fixture();
    let (path, _file) = config(json!([entry(&pair, false, None)]), now(), 3600);
    let (status, value) = send(router_with_path(path), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["verdict"], "valid");
    assert_eq!(value["product_id"], PRODUCT);
    assert_eq!(value["version"], "1.4.0");

    let (stale, _stale_file) = config(
        json!([entry(&pair, false, None)]),
        now().saturating_sub(7200),
        3600,
    );
    let (status, value) = send(router_with_path(stale), body(&manifest, PACKAGE)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "TRUST_SNAPSHOT_STALE");

    let trusted = TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        &hex::encode(pair.public_key().as_ref()),
    )
    .unwrap();
    let auth = Ed25519Trust::new(vec![trusted], now());
    let trust = auth.package(PACKAGE);
    let product = ProductId::new(PRODUCT).unwrap();
    let mut registry = Registry::new(3);
    registry.add_module("pos", Version::new(2, 0, 0)).unwrap();
    registry.allow_permission("kitchen.read").unwrap();
    registry.allow_permission("kitchen.write").unwrap();
    let receipt = registry
        .install(&trust, "install-kitchen-e2e", manifest.clone())
        .unwrap();
    assert_eq!(receipt.command_id, "install-kitchen-e2e");
    assert_eq!(receipt.product_id, product);
    assert_eq!(receipt.version, Version::new(1, 4, 0));
    assert_eq!(receipt.digest, package_digest(PACKAGE));
    registry.enable(&trust, &product).unwrap();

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
