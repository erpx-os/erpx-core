#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;

use erpx_catalog::{
    Ed25519Trust, Manifest, ProductId, Registry, Surface, TrustError, TrustPort, TrustedEntry,
    Version, signing_payload,
};

const SAMPLE: &str = include_str!("fixtures/external-product.json");
const SIGNING_DOMAIN: &str = "erpx-catalog-manifest-v1";
const PUBLISHER: &str = "Example Kitchen Ltd";
const OWNER: &str = "kitchen-team";
const PRODUCT: &str = "external.example.kitchen";
const PUBLIC_KEY: &str = "14de147e2b985c398d1e72cdb834da106459466dceb7a92f961011303e7c98ff";
const OTHER_PUBLIC_KEY: &str = "8a99915eda82fdaed9aafd941ba5c227682d69d70869119e0e8c489d054ceb06";
const SIGNATURE: &str = "e676f8e714f3d4688317b6458c6342c7f1bc8b9c0c05eb5e7febe239e25bbf4a5fdfd775cbc318239d964bbf31066e1d10bb44fd749f7d2ec9444f7c1c98940f";
const PACKAGE: &[u8] = b"example-kitchen-package-v1";
const PACKAGE_DIGEST: &str = "b2d2f0eabd38e60896ff88a0334c1642c6635126a6a77f9785000aee452fbb5f";
const PACKAGE_SIGNATURE: &str = "ba50e528c3b516b9a3df8316bdff5b58db34c1869bb665565d26d21a792a4148a35c0912cfbe9eeb12cc2abb120fff500116f6bb85644b19929694f3bb9fc001";
const NOW: u64 = 1_700_000_000;
const CLEARED_JSON: &str = r#"{"schema":1,"product_id":"external.example.kitchen","owner":"kitchen-team","publisher":"Example Kitchen Ltd","version":"1.4.0","digest":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","provides_api_major":3,"requires_api_major_min":2,"surfaces":["standalone","shell","window"],"permissions":["kitchen.read","kitchen.write"],"routes":["/kitchen","/kitchen/orders"],"entrypoint":"/kitchen","depends_on":[{"module":"pos","min_version":"2.0.0"}],"companies":["acme"],"migration":{"id":"kitchen-0001","reversible":true}}"#;

fn entry() -> TrustedEntry {
    TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        PUBLIC_KEY,
    )
    .unwrap()
}

fn trust(entries: Vec<TrustedEntry>) -> Ed25519Trust {
    Ed25519Trust::new(entries, NOW)
}

fn signed() -> Manifest {
    let mut manifest = Manifest::from_json(SAMPLE).unwrap();
    manifest.signature = Some(SIGNATURE.to_string());
    manifest
}

fn registry() -> Registry {
    let mut registry = Registry::new(3);
    registry.add_module("pos", Version::new(3, 2, 0)).unwrap();
    registry.allow_permission("kitchen.read").unwrap();
    registry.allow_permission("kitchen.write").unwrap();
    registry
}

fn snapshot_trust(
    entries: Vec<TrustedEntry>,
    issued_at_unix: u64,
    max_age_secs: u64,
    now_unix: u64,
) -> Result<Ed25519Trust, TrustError> {
    Ed25519Trust::new_with_snapshot(entries, issued_at_unix, max_age_secs, now_unix)
}

fn fresh_trust(entries: Vec<TrustedEntry>) -> Ed25519Trust {
    snapshot_trust(entries, NOW, 3600, NOW).unwrap()
}

#[test]
fn valid_fixture_installs_and_opens() {
    let trust = trust(vec![entry()]);
    let manifest = signed();
    assert_eq!(trust.verify(&manifest), Ok(PUBLISHER.to_string()));
    let mut expected = SIGNING_DOMAIN.as_bytes().to_vec();
    expected.push(0);
    expected.extend_from_slice(CLEARED_JSON.as_bytes());
    assert_eq!(signing_payload(&manifest).unwrap(), expected);
    let mut manifest = manifest;
    manifest.digest = PACKAGE_DIGEST.to_string();
    manifest.signature = Some(PACKAGE_SIGNATURE.to_string());
    let trust = trust.package(PACKAGE);
    let mut registry = registry();
    let product = ProductId::new(PRODUCT).unwrap();
    registry
        .install(&trust, "install-kitchen-ed25519", manifest)
        .unwrap();
    registry.enable(&trust, &product).unwrap();
    let granted: BTreeSet<String> = ["kitchen.read", "kitchen.write"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let opened = registry
        .open(&product, Surface::Shell, &granted, Some("acme"))
        .unwrap();
    assert_eq!(opened.version, Version::new(1, 4, 0));
    assert_eq!(opened.route, "/kitchen");
}

#[test]
fn tampered_manifest_fails() {
    let trust = trust(vec![entry()]);
    let mut manifest = signed();
    manifest.entrypoint = "/kitchen/orders".to_string();
    assert_eq!(
        trust.verify(&manifest),
        Err(TrustError::UnknownSigner(PUBLISHER.to_string()))
    );
    let mut manifest = signed();
    manifest.digest = PACKAGE_DIGEST.to_string();
    assert_eq!(
        trust.verify(&manifest),
        Err(TrustError::UnknownSigner(PUBLISHER.to_string()))
    );
}

#[test]
fn wrong_key_product_publisher_and_owner_fail() {
    let manifest = signed();
    let unknown = Err(TrustError::UnknownSigner(PUBLISHER.to_string()));
    let wrong_key = TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        OTHER_PUBLIC_KEY,
    )
    .unwrap();
    assert_eq!(trust(vec![wrong_key]).verify(&manifest), unknown);
    let wrong_product = TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new("external.example.other").unwrap(),
        PUBLIC_KEY,
    )
    .unwrap();
    assert_eq!(trust(vec![wrong_product]).verify(&manifest), unknown);
    let wrong_publisher = TrustedEntry::new(
        "Other Ltd",
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        PUBLIC_KEY,
    )
    .unwrap();
    assert_eq!(trust(vec![wrong_publisher]).verify(&manifest), unknown);
    let wrong_owner = TrustedEntry::new(
        PUBLISHER,
        "other-team",
        ProductId::new(PRODUCT).unwrap(),
        PUBLIC_KEY,
    )
    .unwrap();
    assert_eq!(trust(vec![wrong_owner]).verify(&manifest), unknown);
}

#[test]
fn revoked_and_expired_entries_fail() {
    let manifest = signed();
    assert_eq!(
        trust(vec![entry().revoked()]).verify(&manifest),
        Err(TrustError::Revoked)
    );
    assert_eq!(
        trust(vec![entry().expires_at(NOW)]).verify(&manifest),
        Err(TrustError::Expired)
    );
    assert_eq!(
        trust(vec![entry().expires_at(NOW + 3600)]).verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
}

#[test]
fn unsigned_and_malformed_signatures_fail() {
    let trust = trust(vec![entry()]);
    let mut manifest = signed();
    manifest.signature = None;
    assert_eq!(trust.verify(&manifest), Err(TrustError::Unsigned));
    let mut manifest = signed();
    manifest.signature = Some("abcd".to_string());
    assert_eq!(
        trust.verify(&manifest),
        Err(TrustError::UnknownSigner(PUBLISHER.to_string()))
    );
}

#[test]
fn package_digest_must_match_supplied_bytes() {
    let trust = trust(vec![entry()]);
    let mut manifest = signed();
    manifest.digest = PACKAGE_DIGEST.to_string();
    manifest.signature = Some(PACKAGE_SIGNATURE.to_string());
    assert_eq!(
        trust.package(PACKAGE).verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
    assert_eq!(
        trust
            .package(b"example-kitchen-package-v2")
            .verify(&manifest),
        Err(TrustError::DigestMismatch)
    );
}

#[test]
fn snapshot_age_below_max_age_verifies() {
    let manifest = signed();
    let at_issue = snapshot_trust(vec![entry()], NOW, 3600, NOW).unwrap();
    assert_eq!(at_issue.verify(&manifest), Ok(PUBLISHER.to_string()));
    let before_boundary = snapshot_trust(vec![entry()], NOW, 3600, NOW + 3599).unwrap();
    assert_eq!(
        before_boundary.verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
}

#[test]
fn snapshot_age_at_or_above_max_age_is_stale() {
    assert!(matches!(
        snapshot_trust(vec![entry()], NOW, 3600, NOW + 3600),
        Err(TrustError::Expired)
    ));
    assert!(matches!(
        snapshot_trust(vec![entry()], NOW, 3600, NOW + 7200),
        Err(TrustError::Expired)
    ));
}

#[test]
fn future_dated_snapshot_is_stale() {
    assert!(matches!(
        snapshot_trust(vec![entry()], NOW + 1, 3600, NOW),
        Err(TrustError::Expired)
    ));
    assert!(matches!(
        snapshot_trust(vec![entry()], NOW + 3600, 3600, NOW),
        Err(TrustError::Expired)
    ));
}

#[test]
fn zero_max_age_snapshot_is_always_stale() {
    assert!(matches!(
        snapshot_trust(vec![entry()], NOW, 0, NOW),
        Err(TrustError::Expired)
    ));
    assert!(matches!(
        snapshot_trust(vec![entry()], NOW, 0, NOW + 1),
        Err(TrustError::Expired)
    ));
}

#[test]
fn fresh_snapshot_keeps_key_expiry_boundary() {
    let manifest = signed();
    let before_key_expiry =
        snapshot_trust(vec![entry().expires_at(NOW + 3600)], NOW, 7200, NOW + 3599).unwrap();
    assert_eq!(
        before_key_expiry.verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
    let at_key_expiry =
        snapshot_trust(vec![entry().expires_at(NOW + 3600)], NOW, 7200, NOW + 3600).unwrap();
    assert_eq!(at_key_expiry.verify(&manifest), Err(TrustError::Expired));
}

#[test]
fn revoked_entry_wins_over_live_entry_for_same_identity() {
    let manifest = signed();
    assert_eq!(
        trust(vec![entry().revoked(), entry()]).verify(&manifest),
        Err(TrustError::Revoked)
    );
    assert_eq!(
        trust(vec![entry(), entry().revoked()]).verify(&manifest),
        Err(TrustError::Revoked)
    );
    let other_key_revoked = TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        OTHER_PUBLIC_KEY,
    )
    .unwrap()
    .revoked();
    assert_eq!(
        trust(vec![entry(), other_key_revoked]).verify(&manifest),
        Err(TrustError::Revoked)
    );
    assert_eq!(
        trust(vec![entry().expires_at(NOW).revoked()]).verify(&manifest),
        Err(TrustError::Revoked)
    );
    assert_eq!(
        fresh_trust(vec![entry(), entry().revoked()]).verify(&manifest),
        Err(TrustError::Revoked)
    );
}

#[test]
fn empty_snapshot_denies() {
    let manifest = signed();
    assert_eq!(
        fresh_trust(vec![]).verify(&manifest),
        Err(TrustError::UnknownSigner(PUBLISHER.to_string()))
    );
    assert_eq!(
        trust(vec![]).verify(&manifest),
        Err(TrustError::UnknownSigner(PUBLISHER.to_string()))
    );
}

#[test]
fn snapshot_without_matching_entry_denies() {
    let manifest = signed();
    let wrong_product = TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new("external.example.other").unwrap(),
        PUBLIC_KEY,
    )
    .unwrap();
    assert_eq!(
        fresh_trust(vec![wrong_product]).verify(&manifest),
        Err(TrustError::UnknownSigner(PUBLISHER.to_string()))
    );
}
