#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;

use erpx_catalog::{
    Dependency, Ed25519Trust, Error, FileStore, Manifest, Migration, ProductId, Registry,
    RegistryStore, Surface, TrustError, TrustPort, TrustSnapshot, TrustedEntry, Version,
    package_digest, sign,
};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair};

const FIXTURE_CARGO: &str = include_str!("../../../fixtures/external-product/Cargo.toml");
const FIXTURE_LIB: &str = include_str!("../../../fixtures/external-product/src/lib.rs");
const PACKAGE: &[u8] = b"example-kitchen-package-v1";
const CORE_PACKAGE: &[u8] = b"core-pos-package-v1";
const PUBLISHER: &str = "Example Kitchen Ltd";
const OWNER: &str = "kitchen-team";
const PRODUCT: &str = "external.example.kitchen";
const CORE_PUBLISHER: &str = "Example POS Ltd";
const CORE_OWNER: &str = "pos-team";
const CORE_PRODUCT: &str = "core.pos";
const NOW: u64 = 1_700_000_000;
const SEED7_PUBLIC_KEY: &str = "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";
const SEED7_SIGNATURE: &str = "f080003bc7309a8e29fbae8634f32332e1b1a312fbe193a0fdab44f64dec04ac703dc3d44645a86d4031eea2a61109d1232f209d3fd53457d97ad4446d8c5101";

fn key_pair() -> (Ed25519KeyPair, Vec<u8>) {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let bytes = pkcs8.as_ref().to_vec();
    (Ed25519KeyPair::from_pkcs8(&bytes).unwrap(), bytes)
}

fn entry(pair: &Ed25519KeyPair, publisher: &str, owner: &str, product: &str) -> TrustedEntry {
    TrustedEntry::new(
        publisher,
        owner,
        ProductId::new(product).unwrap(),
        &hex::encode(pair.public_key().as_ref()),
    )
    .unwrap()
}

fn signed(pkcs8: &[u8], manifest: &Manifest) -> Manifest {
    let mut signed = manifest.clone();
    signed.signature = Some(sign(pkcs8, &signed).unwrap());
    signed
}

fn external_manifest() -> Manifest {
    Manifest {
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
    }
}

fn core_manifest() -> Manifest {
    Manifest {
        schema: 1,
        product_id: ProductId::new(CORE_PRODUCT).unwrap(),
        owner: CORE_OWNER.to_string(),
        publisher: CORE_PUBLISHER.to_string(),
        version: Version::new(3, 2, 0),
        digest: package_digest(CORE_PACKAGE),
        signature: None,
        provides_api_major: 3,
        requires_api_major_min: 3,
        surfaces: vec![Surface::Standalone],
        permissions: vec!["pos.sale.create".to_string()],
        routes: vec!["/pos".to_string()],
        entrypoint: "/pos".to_string(),
        depends_on: Vec::new(),
        companies: Vec::new(),
        migration: Migration {
            id: "pos-0001".to_string(),
            reversible: true,
        },
        default_workflow: None,
    }
}

fn registry() -> Registry {
    let mut registry = Registry::new(3);
    registry.add_module("pos", Version::new(3, 2, 0)).unwrap();
    registry.allow_permission("kitchen.read").unwrap();
    registry.allow_permission("kitchen.write").unwrap();
    registry.allow_permission("pos.sale.create").unwrap();
    registry
}

fn granted(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn fixed_key(seed: u8) -> (Ed25519KeyPair, Vec<u8>) {
    let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
    let mut bytes = vec![
        0x30, 0x51, 0x02, 0x01, 0x01, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    bytes.extend_from_slice(&[seed; 32]);
    bytes.extend_from_slice(&[0x81, 0x21, 0x00]);
    bytes.extend_from_slice(pair.public_key().as_ref());
    (Ed25519KeyPair::from_pkcs8(&bytes).unwrap(), bytes)
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new() -> Self {
        for _ in 0..16 {
            let mut suffix = [0u8; 8];
            SystemRandom::new().fill(&mut suffix).unwrap();
            let path = std::env::temp_dir().join(format!(
                "erpx-catalog-external-{}-{}",
                std::process::id(),
                hex::encode(suffix)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        }
        panic!("could not create unique temp dir");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn permission_probe(registry: &mut Registry, pkcs8: &[u8], trust: &Ed25519Trust) -> Error {
    let mut probe = external_manifest();
    probe.version = Version::new(9, 9, 9);
    probe.permissions = vec!["kitchen.admin".to_string()];
    registry
        .install(
            &trust.package(PACKAGE),
            "probe-permission",
            signed(pkcs8, &probe),
        )
        .unwrap_err()
}

fn dependency_probe(registry: &mut Registry, pkcs8: &[u8], trust: &Ed25519Trust) -> Error {
    let mut probe = external_manifest();
    probe.version = Version::new(9, 9, 8);
    probe.depends_on = vec![Dependency {
        module: "pos".to_string(),
        min_version: Version::new(9, 9, 9),
    }];
    registry
        .install(
            &trust.package(PACKAGE),
            "probe-dependency",
            signed(pkcs8, &probe),
        )
        .unwrap_err()
}

#[test]
fn fixture_crate_is_detached_with_path_dependency() {
    assert!(FIXTURE_CARGO.contains("name = \"erpx-external-product-fixture\""));
    assert!(FIXTURE_CARGO.contains("edition = \"2024\""));
    assert!(FIXTURE_CARGO.contains("[workspace]"));
    assert!(FIXTURE_CARGO.contains("path = \"../../platform/catalog\""));
    assert!(FIXTURE_LIB.contains("external.example.kitchen"));
    assert!(FIXTURE_LIB.contains("example-kitchen-package-v1"));
    assert!(FIXTURE_LIB.contains("pub fn unsigned"));
    assert!(FIXTURE_LIB.contains("pub fn manifest"));
}

#[test]
fn independently_built_external_product_installs_without_changing_host() {
    let (external_pair, external_pkcs8) = key_pair();
    let (core_pair, core_pkcs8) = key_pair();
    let external_trust =
        Ed25519Trust::new(vec![entry(&external_pair, PUBLISHER, OWNER, PRODUCT)], NOW);
    let core_trust = Ed25519Trust::new(
        vec![entry(&core_pair, CORE_PUBLISHER, CORE_OWNER, CORE_PRODUCT)],
        NOW,
    );
    let mut registry = registry();
    let host_before = registry.host_api_major();
    let core_id = ProductId::new(CORE_PRODUCT).unwrap();
    let product = ProductId::new(PRODUCT).unwrap();

    registry
        .install(
            &core_trust.package(CORE_PACKAGE),
            "install-core-pos",
            signed(&core_pkcs8, &core_manifest()),
        )
        .unwrap();
    registry
        .enable(&core_trust.package(CORE_PACKAGE), &core_id)
        .unwrap();
    let core_before = registry
        .open(
            &core_id,
            Surface::Standalone,
            &granted(&["pos.sale.create"]),
            None,
        )
        .unwrap();
    let permission_before = permission_probe(&mut registry, &external_pkcs8, &external_trust);
    let dependency_before = dependency_probe(&mut registry, &external_pkcs8, &external_trust);

    registry
        .install(
            &external_trust.package(PACKAGE),
            "install-external-kitchen",
            signed(&external_pkcs8, &external_manifest()),
        )
        .unwrap();
    registry
        .enable(&external_trust.package(PACKAGE), &product)
        .unwrap();
    let opened = registry
        .open(
            &product,
            Surface::Shell,
            &granted(&["kitchen.read", "kitchen.write"]),
            Some("acme"),
        )
        .unwrap();
    assert_eq!(opened.version, Version::new(1, 4, 0));
    assert_eq!(opened.route, "/kitchen");
    assert_eq!(opened.surface, Surface::Shell);
    assert!(registry.visible(
        &product,
        &granted(&["kitchen.read", "kitchen.write"]),
        Some("acme")
    ));

    assert_eq!(registry.host_api_major(), host_before);
    assert_eq!(
        registry.active_version(&core_id),
        Some(Version::new(3, 2, 0))
    );
    assert_eq!(
        registry
            .open(
                &core_id,
                Surface::Standalone,
                &granted(&["pos.sale.create"]),
                None
            )
            .unwrap(),
        core_before
    );
    assert_eq!(
        permission_probe(&mut registry, &external_pkcs8, &external_trust),
        permission_before
    );
    assert_eq!(
        dependency_probe(&mut registry, &external_pkcs8, &external_trust),
        dependency_before
    );
    assert_eq!(
        permission_before,
        Error::UnknownPermission("kitchen.admin".to_string())
    );
    assert_eq!(
        dependency_before,
        Error::MissingDependency {
            module: "pos".to_string(),
            required: Version::new(9, 9, 9),
            found: Some(Version::new(3, 2, 0)),
        }
    );
}

#[test]
fn reproducible_signed_install_revocation_freshness_and_shell_launch_conformance() {
    let (pair, pkcs8) = fixed_key(7);
    let (again_pair, again_pkcs8) = fixed_key(7);
    assert_eq!(pkcs8, again_pkcs8);
    assert_eq!(
        hex::encode(pair.public_key().as_ref()),
        hex::encode(again_pair.public_key().as_ref())
    );
    let manifest = signed(&pkcs8, &external_manifest());
    assert_eq!(manifest, signed(&again_pkcs8, &external_manifest()));
    assert_eq!(hex::encode(pair.public_key().as_ref()), SEED7_PUBLIC_KEY);
    assert_eq!(manifest.signature.as_deref(), Some(SEED7_SIGNATURE));
    let product = ProductId::new(PRODUCT).unwrap();
    let live_entry = entry(&pair, PUBLISHER, OWNER, PRODUCT);
    let fresh = |entries: Vec<TrustedEntry>| {
        Ed25519Trust::from_snapshot(TrustSnapshot::new(entries, NOW, 3600), NOW).unwrap()
    };
    let authority = fresh(vec![live_entry.clone()]);
    assert_eq!(
        authority.package(PACKAGE).verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
    assert!(matches!(
        Ed25519Trust::from_snapshot(
            TrustSnapshot::new(vec![live_entry.clone()], NOW, 3600),
            NOW + 3600
        ),
        Err(TrustError::Expired)
    ));
    assert!(matches!(
        Ed25519Trust::from_snapshot(
            TrustSnapshot::new(vec![live_entry.clone()], NOW + 60, 3600),
            NOW
        ),
        Err(TrustError::Expired)
    ));
    let just_fresh = Ed25519Trust::from_snapshot(
        TrustSnapshot::new(vec![live_entry.clone()], NOW, 3600),
        NOW + 3599,
    )
    .unwrap();
    assert_eq!(
        just_fresh.package(PACKAGE).verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
    assert!(matches!(
        Ed25519Trust::from_snapshot(TrustSnapshot::new(vec![live_entry.clone()], NOW, 0), NOW),
        Err(TrustError::Expired)
    ));
    assert_eq!(
        Ed25519Trust::new(vec![live_entry.clone().expires_at(NOW + 1)], NOW).verify(&manifest),
        Ok(PUBLISHER.to_string())
    );
    assert_eq!(
        Ed25519Trust::new(vec![live_entry.clone().expires_at(NOW)], NOW).verify(&manifest),
        Err(TrustError::Expired)
    );

    let mut registry = registry();
    let revoked = fresh(vec![live_entry.clone(), live_entry.clone().revoked()]);
    assert_eq!(
        registry.install(
            &revoked.package(PACKAGE),
            "install-conformance",
            manifest.clone()
        ),
        Err(Error::Trust(TrustError::Revoked))
    );
    assert_eq!(registry.staged_version(&product), None);
    assert_eq!(
        registry.install(
            &authority.package(b"example-kitchen-package-v2"),
            "install-conformance",
            manifest.clone()
        ),
        Err(Error::Trust(TrustError::DigestMismatch))
    );
    assert_eq!(registry.staged_version(&product), None);
    let mut tampered = manifest.clone();
    tampered.entrypoint = "/kitchen/orders".to_string();
    assert_eq!(
        registry.install(&authority.package(PACKAGE), "install-conformance", tampered),
        Err(Error::Trust(TrustError::UnknownSigner(
            PUBLISHER.to_string()
        )))
    );
    assert_eq!(registry.staged_version(&product), None);

    let receipt = registry
        .install(
            &authority.package(PACKAGE),
            "install-conformance",
            manifest.clone(),
        )
        .unwrap();
    assert_eq!(receipt.command_id, "install-conformance");
    assert_eq!(receipt.product_id, product);
    assert_eq!(receipt.version, Version::new(1, 4, 0));
    assert_eq!(receipt.digest, package_digest(PACKAGE));
    registry
        .enable(&authority.package(PACKAGE), &product)
        .unwrap();
    let opened = registry
        .open(
            &product,
            Surface::Shell,
            &granted(&["kitchen.read", "kitchen.write"]),
            Some("acme"),
        )
        .unwrap();
    assert_eq!(opened.version, Version::new(1, 4, 0));
    assert_eq!(opened.route, "/kitchen");
    assert_eq!(opened.surface, Surface::Shell);
    assert_eq!(opened.product_id, product);
    assert!(registry.visible(
        &product,
        &granted(&["kitchen.read", "kitchen.write"]),
        Some("acme")
    ));
    assert_eq!(
        registry.open(
            &product,
            Surface::Shell,
            &granted(&["kitchen.read", "kitchen.write"]),
            Some("other"),
        ),
        Err(Error::AccessDenied {
            product: product.clone(),
            reason: "company_not_allowed",
        })
    );
    assert_eq!(
        registry.open(
            &product,
            Surface::Shell,
            &granted(&["kitchen.read"]),
            Some("acme"),
        ),
        Err(Error::AccessDenied {
            product: product.clone(),
            reason: "missing_permission",
        })
    );
    assert!(!registry.visible(
        &product,
        &granted(&["kitchen.read", "kitchen.write"]),
        Some("other")
    ));

    let tmp = TempDir::new();
    let store = FileStore::new(tmp.0.join("registry.json"));
    store.save(&registry).unwrap();
    let mut loaded = store.load().unwrap().unwrap();
    assert_eq!(
        loaded.install(
            &revoked.package(PACKAGE),
            "install-conformance",
            manifest.clone()
        ),
        Err(Error::Trust(TrustError::Revoked))
    );
    assert_eq!(
        loaded.install(
            &authority.package(PACKAGE),
            "install-conformance",
            manifest.clone()
        ),
        Ok(receipt.clone())
    );
    assert_eq!(
        loaded.enable(&revoked.package(PACKAGE), &product),
        Err(Error::Trust(TrustError::Revoked))
    );
    assert_eq!(loaded.active_version(&product), Some(Version::new(1, 4, 0)));
    assert_eq!(
        loaded
            .open(
                &product,
                Surface::Shell,
                &granted(&["kitchen.read", "kitchen.write"]),
                Some("acme"),
            )
            .unwrap(),
        opened
    );
    assert!(loaded.visible(
        &product,
        &granted(&["kitchen.read", "kitchen.write"]),
        Some("acme")
    ));
    loaded
        .enable(&authority.package(PACKAGE), &product)
        .unwrap();
    assert_eq!(
        loaded
            .open(
                &product,
                Surface::Shell,
                &granted(&["kitchen.read", "kitchen.write"]),
                Some("acme"),
            )
            .unwrap(),
        opened
    );

    let removed = loaded.uninstall(&product, true).unwrap();
    assert_eq!(removed.product_id, product);
    assert_eq!(removed.version, Version::new(1, 4, 0));
    assert!(removed.keep_data);
    assert_eq!(loaded.staged_version(&product), None);
    assert_eq!(loaded.active_version(&product), None);
    assert_eq!(
        loaded.open(
            &product,
            Surface::Shell,
            &granted(&["kitchen.read", "kitchen.write"]),
            Some("acme"),
        ),
        Err(Error::NotFound(product.clone()))
    );
}
