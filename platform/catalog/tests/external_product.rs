#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;

use erpx_catalog::{
    Dependency, Ed25519Trust, Error, Manifest, Migration, ProductId, Registry, Surface,
    TrustedEntry, Version, package_digest, sign,
};
use ring::rand::SystemRandom;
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
