#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use erpx_catalog::{
    Ed25519Trust, Error, FileStore, Manifest, ProductId, Registry, RegistryStore, StoreError,
    Surface, TrustError, TrustPort, TrustedEntry, Version,
};

const SAMPLE: &str = include_str!("fixtures/external-product.json");
const PUBLISHER: &str = "Example Kitchen Ltd";
const OWNER: &str = "kitchen-team";
const PRODUCT: &str = "external.example.kitchen";
const PUBLIC_KEY: &str = "14de147e2b985c398d1e72cdb834da106459466dceb7a92f961011303e7c98ff";
const SIGNATURE: &str = "e676f8e714f3d4688317b6458c6342c7f1bc8b9c0c05eb5e7febe239e25bbf4a5fdfd775cbc318239d964bbf31066e1d10bb44fd749f7d2ec9444f7c1c98940f";
const PACKAGE: &[u8] = b"example-kitchen-package-v1";
const PACKAGE_DIGEST: &str = "b2d2f0eabd38e60896ff88a0334c1642c6635126a6a77f9785000aee452fbb5f";
const PACKAGE_SIGNATURE: &str = "ba50e528c3b516b9a3df8316bdff5b58db34c1869bb665565d26d21a792a4148a35c0912cfbe9eeb12cc2abb120fff500116f6bb85644b19929694f3bb9fc001";
const OTHER_DIGEST: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const NOW: u64 = 1_700_000_000;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "erpx-catalog-persistence-{}-{next}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct FakeTrust {
    signers: BTreeSet<String>,
    revoked: BTreeSet<String>,
}

impl FakeTrust {
    fn new() -> Self {
        Self {
            signers: BTreeSet::from(["example-kitchen-ci".to_string()]),
            revoked: BTreeSet::new(),
        }
    }

    fn revoking(signer: &str) -> Self {
        let mut trust = Self::new();
        trust.revoked.insert(signer.to_string());
        trust
    }
}

impl TrustPort for FakeTrust {
    fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
        let signature = manifest.signature.as_deref().ok_or(TrustError::Unsigned)?;
        let signer = signature.strip_prefix("sig:").ok_or(TrustError::Unsigned)?;
        if self.revoked.contains(signer) {
            return Err(TrustError::Revoked);
        }
        if !self.signers.contains(signer) {
            return Err(TrustError::UnknownSigner(signer.to_string()));
        }
        Ok(signer.to_string())
    }
}

fn entry() -> TrustedEntry {
    TrustedEntry::new(
        PUBLISHER,
        OWNER,
        ProductId::new(PRODUCT).unwrap(),
        PUBLIC_KEY,
    )
    .unwrap()
}

fn authority() -> Ed25519Trust {
    Ed25519Trust::new(vec![entry()], NOW)
}

fn sample() -> Manifest {
    Manifest::from_json(SAMPLE).unwrap()
}

fn signed() -> Manifest {
    let mut manifest = sample();
    manifest.signature = Some(SIGNATURE.to_string());
    manifest
}

fn package_manifest() -> Manifest {
    let mut manifest = signed();
    manifest.digest = PACKAGE_DIGEST.to_string();
    manifest.signature = Some(PACKAGE_SIGNATURE.to_string());
    manifest
}

fn configured() -> Registry {
    let mut registry = Registry::new(3);
    registry.add_module("pos", Version::new(3, 2, 0)).unwrap();
    registry.allow_permission("kitchen.read").unwrap();
    registry.allow_permission("kitchen.write").unwrap();
    registry
}

fn granted() -> BTreeSet<String> {
    ["kitchen.read", "kitchen.write"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

fn product() -> ProductId {
    ProductId::new(PRODUCT).unwrap()
}

fn install_enabled(
    registry: &mut Registry,
    trust: &dyn TrustPort,
    command_id: &str,
    manifest: Manifest,
) {
    let id = manifest.product_id.clone();
    registry.install(trust, command_id, manifest).unwrap();
    registry.enable(trust, &id).unwrap();
}

#[test]
fn install_enable_save_reload_opens_shell_with_same_grant() {
    let tmp = TempDir::new();
    let store = FileStore::new(tmp.path().join("registry.json"));
    let trust = authority();
    let package = trust.package(PACKAGE);
    let mut registry = configured();
    let receipt = registry
        .install(&package, "install-kitchen-ed25519", package_manifest())
        .unwrap();
    assert_eq!(receipt.command_id, "install-kitchen-ed25519");
    assert_eq!(receipt.product_id, product());
    assert_eq!(receipt.version, Version::new(1, 4, 0));
    assert_eq!(receipt.digest, PACKAGE_DIGEST);
    registry.enable(&package, &product()).unwrap();
    let before = registry
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();

    store.save(&registry).unwrap();

    let mut loaded = store.load().unwrap().unwrap();
    assert_eq!(loaded.host_api_major(), 3);
    assert_eq!(
        loaded.active_version(&product()),
        Some(Version::new(1, 4, 0))
    );
    assert_eq!(
        loaded.staged_version(&product()),
        Some(Version::new(1, 4, 0))
    );
    let after = loaded
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();
    assert_eq!(after, before);
    assert_eq!(after.route, "/kitchen");
    assert!(loaded.visible(&product(), &granted(), Some("acme")));
    let reloaded_trust = authority();
    loaded
        .enable(&reloaded_trust.package(PACKAGE), &product())
        .unwrap();
}

#[test]
fn replayed_install_after_reload_is_idempotent() {
    let tmp = TempDir::new();
    let store = FileStore::new(tmp.path().join("registry.json"));
    let trust = authority();
    let package = trust.package(PACKAGE);
    let mut registry = configured();
    let receipt = registry
        .install(&package, "install-kitchen-ed25519", package_manifest())
        .unwrap();

    store.save(&registry).unwrap();

    let mut loaded = store.load().unwrap().unwrap();
    assert_eq!(loaded.active_version(&product()), None);
    let replay = loaded
        .install(&package, "install-kitchen-ed25519", package_manifest())
        .unwrap();
    assert_eq!(replay, receipt);
    let mut changed = package_manifest();
    changed.companies.push("another-company".to_string());
    assert_eq!(
        loaded.install(&package, "install-kitchen-ed25519", changed),
        Err(Error::CommandConflict(
            "install-kitchen-ed25519".to_string()
        ))
    );
    assert_eq!(
        loaded.staged_version(&product()),
        Some(Version::new(1, 4, 0))
    );
    assert_eq!(loaded.active_version(&product()), None);

    loaded.enable(&package, &product()).unwrap();
    let opened = loaded
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();
    assert_eq!(opened.version, Version::new(1, 4, 0));
    assert_eq!(opened.route, "/kitchen");
    assert_eq!(
        loaded.install(
            &package,
            "install-kitchen-ed25519-again",
            package_manifest()
        ),
        Err(Error::DuplicateInstall {
            product: product(),
            version: Version::new(1, 4, 0)
        })
    );
}

#[test]
fn rollback_after_reload_uses_preserved_history_and_reverifies() {
    let tmp = TempDir::new();
    let store = FileStore::new(tmp.path().join("registry.json"));
    let trust = FakeTrust::new();
    let mut registry = configured();
    install_enabled(&mut registry, &trust, "install-v1", sample());
    let mut upgrade = sample();
    upgrade.version = Version::new(1, 5, 0);
    upgrade.digest = OTHER_DIGEST.to_string();
    upgrade.entrypoint = "/kitchen/orders".to_string();
    registry.install(&trust, "install-v2", upgrade).unwrap();
    registry.enable(&trust, &product()).unwrap();
    assert_eq!(
        registry.active_version(&product()),
        Some(Version::new(1, 5, 0))
    );

    store.save(&registry).unwrap();

    let mut loaded = store.load().unwrap().unwrap();
    assert_eq!(
        loaded.active_version(&product()),
        Some(Version::new(1, 5, 0))
    );
    assert_eq!(
        loaded.rollback(&FakeTrust::revoking("example-kitchen-ci"), &product()),
        Err(Error::Trust(TrustError::Revoked))
    );
    assert_eq!(
        loaded.active_version(&product()),
        Some(Version::new(1, 5, 0))
    );
    let rolled_back = loaded.rollback(&trust, &product()).unwrap();
    assert_eq!(rolled_back.version, Version::new(1, 4, 0));
    assert_eq!(
        loaded.active_version(&product()),
        Some(Version::new(1, 4, 0))
    );
    let opened = loaded
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();
    assert_eq!(opened.version, Version::new(1, 4, 0));
    assert_eq!(opened.route, "/kitchen");
    assert_eq!(
        loaded.rollback(&trust, &product()),
        Err(Error::NothingToRollBack(product()))
    );
}

#[test]
fn corrupt_snapshot_fails_closed_without_panic() {
    let tmp = TempDir::new();
    let path = tmp.path().join("registry.json");
    let store = FileStore::new(path.clone());
    let trust = authority();
    let package = trust.package(PACKAGE);
    let mut registry = configured();
    install_enabled(
        &mut registry,
        &package,
        "install-kitchen-ed25519",
        package_manifest(),
    );
    store.save(&registry).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();

    std::fs::write(&path, "{").unwrap();
    assert!(matches!(store.load(), Err(StoreError::Corrupt(_))));

    std::fs::write(&path, "").unwrap();
    assert!(matches!(store.load(), Err(StoreError::Corrupt(_))));

    std::fs::write(&path, &saved[..saved.len() / 2]).unwrap();
    assert!(matches!(store.load(), Err(StoreError::Corrupt(_))));

    std::fs::write(&path, saved.replace("\"format\":1", "\"format\":99")).unwrap();
    assert!(matches!(store.load(), Err(StoreError::Format(99))));

    std::fs::write(&path, saved.replace(PACKAGE_DIGEST, "abc")).unwrap();
    assert!(matches!(store.load(), Err(StoreError::Corrupt(_))));

    std::fs::write(&path, &saved).unwrap();
    assert!(store.load().unwrap().is_some());
}

#[test]
fn missing_snapshot_loads_as_none_and_bootstraps_fresh_registry() {
    let tmp = TempDir::new();
    let path = tmp.path().join("missing").join("registry.json");
    let store = FileStore::new(path.clone());
    assert!(matches!(store.load(), Ok(None)));

    let trust = authority();
    let package = trust.package(PACKAGE);
    let mut registry = store.load().unwrap().unwrap_or_else(configured);
    install_enabled(
        &mut registry,
        &package,
        "install-kitchen-ed25519",
        package_manifest(),
    );
    let before = registry
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();

    store.save(&registry).unwrap();
    assert!(path.is_file());

    let loaded = store.load().unwrap().unwrap();
    let after = loaded
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();
    assert_eq!(after, before);
}

#[test]
fn kill_after_install_before_enable_keeps_previous_active_openable_after_reload() {
    let tmp = TempDir::new();
    let store = FileStore::new(tmp.path().join("registry.json"));
    let trust = FakeTrust::new();
    let mut registry = configured();
    install_enabled(&mut registry, &trust, "install-v1", sample());
    let mut upgrade = sample();
    upgrade.version = Version::new(1, 5, 0);
    upgrade.digest = OTHER_DIGEST.to_string();
    upgrade.entrypoint = "/kitchen/orders".to_string();
    registry.install(&trust, "install-v2", upgrade).unwrap();
    assert_eq!(
        registry.active_version(&product()),
        Some(Version::new(1, 4, 0))
    );
    assert_eq!(
        registry.staged_version(&product()),
        Some(Version::new(1, 5, 0))
    );
    store.save(&registry).unwrap();
    drop(registry);

    let mut loaded = store.load().unwrap().unwrap();
    assert_eq!(
        loaded.active_version(&product()),
        Some(Version::new(1, 4, 0))
    );
    assert_eq!(
        loaded.staged_version(&product()),
        Some(Version::new(1, 5, 0))
    );
    let opened = loaded
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();
    assert_eq!(opened.version, Version::new(1, 4, 0));
    assert_ne!(opened.version, Version::new(1, 5, 0));
    assert_eq!(opened.route, "/kitchen");
    assert!(loaded.visible(&product(), &granted(), Some("acme")));

    loaded.enable(&trust, &product()).unwrap();
    assert_eq!(
        loaded.active_version(&product()),
        Some(Version::new(1, 5, 0))
    );
    let upgraded = loaded
        .open(&product(), Surface::Shell, &granted(), Some("acme"))
        .unwrap();
    assert_eq!(upgraded.version, Version::new(1, 5, 0));
    assert_eq!(upgraded.route, "/kitchen/orders");
}
