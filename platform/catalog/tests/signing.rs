#![cfg(not(target_arch = "wasm32"))]

use erpx_catalog::{
    Ed25519Trust, Manifest, ProductId, TrustError, TrustPort, TrustedEntry, WorkflowRef,
    package_digest, sign, signing_payload,
};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};

const SAMPLE: &str = include_str!("fixtures/external-product.json");
const PACKAGE: &[u8] = b"example-kitchen-package-v1";
const PACKAGE_DIGEST: &str = "b2d2f0eabd38e60896ff88a0334c1642c6635126a6a77f9785000aee452fbb5f";
const EMPTY_DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const PUBLISHER: &str = "Example Kitchen Ltd";
const OWNER: &str = "kitchen-team";
const PRODUCT: &str = "external.example.kitchen";
const NOW: u64 = 1_700_000_000;

fn key_pair() -> (Ed25519KeyPair, Vec<u8>) {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let bytes = pkcs8.as_ref().to_vec();
    (Ed25519KeyPair::from_pkcs8(&bytes).unwrap(), bytes)
}

fn entry(pair: &Ed25519KeyPair) -> TrustedEntry {
    TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        &hex::encode(pair.public_key().as_ref()),
    )
    .unwrap()
}

fn trust(pair: &Ed25519KeyPair) -> Ed25519Trust {
    Ed25519Trust::new(vec![entry(pair)], NOW)
}

fn unsigned() -> Manifest {
    let mut manifest = Manifest::from_json(SAMPLE).unwrap();
    manifest.digest = package_digest(PACKAGE);
    manifest
}

fn signed(pkcs8: &[u8], manifest: &Manifest) -> Manifest {
    let mut signed = manifest.clone();
    signed.signature = Some(sign(pkcs8, &signed).unwrap());
    signed
}

#[test]
fn package_digest_matches_known_sha256_vectors() {
    assert_eq!(package_digest(PACKAGE), PACKAGE_DIGEST);
    assert_eq!(package_digest(b""), EMPTY_DIGEST);
}

#[test]
fn generated_key_signs_and_verifies_through_package_trust() {
    let (pair, pkcs8) = key_pair();
    let manifest = signed(&pkcs8, &unsigned());
    let signature = manifest.signature.as_deref().unwrap();
    assert_eq!(signature.len(), 128);
    assert!(signature.chars().all(|c| c.is_ascii_hexdigit()));
    let trust = trust(&pair);
    assert_eq!(trust.verify(&manifest), Ok(PUBLISHER.to_string()));
    assert_eq!(
        trust.package(PACKAGE).verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
}

#[test]
fn preset_signature_is_cleared_before_signing() {
    let (pair, pkcs8) = key_pair();
    let mut preset = unsigned();
    preset.signature = Some("sig:preset".to_string());
    assert_eq!(
        sign(&pkcs8, &preset).unwrap(),
        sign(&pkcs8, &unsigned()).unwrap()
    );
    let manifest = signed(&pkcs8, &preset);
    assert_eq!(trust(&pair).verify(&manifest), Ok(PUBLISHER.to_string()));
}

#[test]
fn tampered_manifest_field_is_rejected() {
    let (pair, pkcs8) = key_pair();
    let trust = trust(&pair);
    let unknown = Err(TrustError::UnknownSigner(PUBLISHER.to_string()));
    let mut entrypoint = signed(&pkcs8, &unsigned());
    entrypoint.entrypoint = "/kitchen/orders".to_string();
    assert_eq!(trust.verify(&entrypoint), unknown);
    let mut version = signed(&pkcs8, &unsigned());
    version.version = erpx_catalog::Version::new(1, 5, 0);
    assert_eq!(trust.verify(&version), unknown);
    let mut digest = signed(&pkcs8, &unsigned());
    digest.digest = "0".repeat(64);
    assert_eq!(trust.verify(&digest), unknown);
}

#[test]
fn default_workflow_reference_is_covered_by_signature() {
    let (pair, pkcs8) = key_pair();
    let trust = trust(&pair);
    let unknown = Err(TrustError::UnknownSigner(PUBLISHER.to_string()));

    assert!(
        !signing_payload(&unsigned())
            .unwrap()
            .windows(b"default_workflow".len())
            .any(|window| window == b"default_workflow")
    );
    let mut with_ref = unsigned();
    with_ref.default_workflow = Some(WorkflowRef::new("approve", 3).unwrap());
    assert!(
        signing_payload(&with_ref)
            .unwrap()
            .windows(b"default_workflow".len())
            .any(|window| window == b"default_workflow")
    );

    let manifest = signed(&pkcs8, &with_ref);
    assert_eq!(trust.verify(&manifest), Ok(PUBLISHER.to_string()));

    let mut tampered_id = manifest.clone();
    tampered_id.default_workflow.as_mut().unwrap().id = "review".to_string();
    assert_eq!(trust.verify(&tampered_id), unknown);

    let mut tampered_version = manifest.clone();
    tampered_version.default_workflow.as_mut().unwrap().version = 4;
    assert_eq!(trust.verify(&tampered_version), unknown);

    let mut removed = manifest.clone();
    removed.default_workflow = None;
    assert_eq!(trust.verify(&removed), unknown);

    let mut added = signed(&pkcs8, &unsigned());
    added.default_workflow = Some(WorkflowRef::new("approve", 3).unwrap());
    assert_eq!(trust.verify(&added), unknown);
}

#[test]
fn sign_rejects_invalid_default_workflow_reference() {
    let (_pair, pkcs8) = key_pair();
    for version in [0, 9_007_199_254_740_992] {
        let mut manifest = unsigned();
        manifest.default_workflow = Some(WorkflowRef {
            id: "approve".to_string(),
            version,
        });
        assert!(sign(&pkcs8, &manifest).is_err());
    }
}

#[test]
fn tampered_package_bytes_are_rejected() {
    let (pair, pkcs8) = key_pair();
    let manifest = signed(&pkcs8, &unsigned());
    assert_eq!(
        trust(&pair)
            .package(b"example-kitchen-package-v2")
            .verify(&manifest),
        Err(TrustError::DigestMismatch)
    );
    assert_eq!(
        trust(&pair).package(b"").verify(&manifest),
        Err(TrustError::DigestMismatch)
    );
}

#[test]
fn signature_from_different_key_is_rejected() {
    let (pair, pkcs8) = key_pair();
    let (other, other_pkcs8) = key_pair();
    let unknown = Err(TrustError::UnknownSigner(PUBLISHER.to_string()));
    let foreign = signed(&other_pkcs8, &unsigned());
    assert_eq!(trust(&pair).verify(&foreign), unknown);
    let foreign_entry = signed(&pkcs8, &unsigned());
    assert_eq!(trust(&other).verify(&foreign_entry), unknown);
}

#[test]
fn invalid_pkcs8_is_rejected() {
    let unknown = Err(TrustError::UnknownSigner(PUBLISHER.to_string()));
    assert_eq!(sign(b"", &unsigned()), unknown);
    assert_eq!(sign(b"not a pkcs8 der", &unsigned()), unknown);
    let (_pair, pkcs8) = key_pair();
    let truncated = &pkcs8[..pkcs8.len() - 1];
    assert_eq!(sign(truncated, &unsigned()), unknown);
}
