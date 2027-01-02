use std::fmt;

#[cfg(not(target_arch = "wasm32"))]
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::registry::{Registry, TrustPort};

#[cfg(not(target_arch = "wasm32"))]
use std::io::Write as _;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(not(target_arch = "wasm32"))]
const FORMAT: u32 = 1;
#[cfg(not(target_arch = "wasm32"))]
const FORMAT_V2: u32 = 2;

#[derive(Debug)]
pub enum StoreError {
    Corrupt(String),
    Format(u32),
    Io(std::io::Error),
    StaleWrite,
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Corrupt(message) => {
                write!(formatter, "corrupt registry snapshot: {message}")
            }
            Self::Format(format) => {
                write!(formatter, "unsupported registry snapshot format: {format}")
            }
            Self::Io(error) => write!(formatter, "registry snapshot io error: {error}"),
            Self::StaleWrite => write!(formatter, "stale registry snapshot write refused"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Corrupt(_) | Self::Format(_) | Self::StaleWrite => None,
        }
    }
}

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        Self::Corrupt(error.to_string())
    }
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Corrupt(error.to_string())
    }
}

pub trait RegistryStore {
    fn load(&self) -> Result<Option<Registry>, StoreError>;
    fn load_revalidated(&self, trust: &dyn TrustPort) -> Result<Option<Registry>, StoreError> {
        let mut registry = self.load()?;
        if let Some(registry) = registry.as_mut()
            && !registry.revalidate_all(trust).is_empty()
        {
            self.save(registry)?;
        }
        Ok(registry)
    }
    fn save(&self, registry: &Registry) -> Result<(), StoreError>;
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot<T> {
    format: u32,
    registry: T,
}

#[cfg(not(target_arch = "wasm32"))]
struct Loaded {
    registry: Registry,
    format: u32,
}

#[cfg(not(target_arch = "wasm32"))]
pub struct FileStore {
    path: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl FileStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl RegistryStore for FileStore {
    fn load(&self) -> Result<Option<Registry>, StoreError> {
        Ok(read_snapshot(&self.path)?.map(|loaded| loaded.registry))
    }

    fn load_revalidated(&self, trust: &dyn TrustPort) -> Result<Option<Registry>, StoreError> {
        let _lock = acquire_lock(&self.path)?;
        let loaded = match read_snapshot(&self.path)? {
            Some(loaded) => loaded,
            None => return Ok(None),
        };
        let format = loaded.format;
        let mut registry = loaded.registry;
        if registry.revalidate_all(trust).is_empty() {
            return Ok(Some(registry));
        }
        let next = registry.generation() + 1;
        let mut updated = registry.clone();
        updated.set_generation(next);
        write_snapshot(&self.path, &updated, format)?;
        registry.set_generation(next);
        Ok(Some(registry))
    }

    fn save(&self, registry: &Registry) -> Result<(), StoreError> {
        registry.validate()?;
        let _lock = acquire_lock(&self.path)?;
        let current = read_snapshot(&self.path)?;
        let expected = registry.generation();
        let stale = match current.as_ref() {
            Some(loaded) => loaded.registry.generation() != expected,
            None => expected != 0,
        };
        if stale {
            return Err(StoreError::StaleWrite);
        }
        let floor = current.map_or(FORMAT, |loaded| loaded.format);
        let mut updated = registry.clone();
        updated.set_generation(expected + 1);
        write_snapshot(&self.path, &updated, floor)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn parent_of(path: &Path) -> Option<&Path> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
}

#[cfg(not(target_arch = "wasm32"))]
fn lock_path(path: &Path) -> PathBuf {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".lock");
    PathBuf::from(lock)
}

#[cfg(not(target_arch = "wasm32"))]
fn acquire_lock(path: &Path) -> Result<std::fs::File, StoreError> {
    if let Some(parent) = parent_of(path) {
        std::fs::create_dir_all(parent)?;
    }
    let lock = lock_path(path);
    match std::fs::symlink_metadata(&lock) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(StoreError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "registry snapshot lock path is not a regular file",
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(StoreError::Io(error)),
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&lock)?;
    file.lock()?;
    Ok(file)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_snapshot(path: &Path) -> Result<Option<Loaded>, StoreError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(StoreError::Io(error)),
    };
    let snapshot: Snapshot<Registry> = serde_json::from_slice(&bytes)?;
    if snapshot.format != FORMAT && snapshot.format != FORMAT_V2 {
        return Err(StoreError::Format(snapshot.format));
    }
    if snapshot.format == FORMAT && snapshot.registry.has_rollbacks() {
        return Err(StoreError::Corrupt(
            "snapshot format 1 contains rollback records".to_string(),
        ));
    }
    snapshot.registry.validate()?;
    Ok(Some(Loaded {
        registry: snapshot.registry,
        format: snapshot.format,
    }))
}

#[cfg(not(target_arch = "wasm32"))]
fn write_snapshot(path: &Path, registry: &Registry, floor: u32) -> Result<(), StoreError> {
    registry.validate()?;
    let required = if registry.has_rollbacks() {
        FORMAT_V2
    } else {
        FORMAT
    };
    let snapshot = Snapshot {
        format: floor.max(required),
        registry,
    };
    let bytes = serde_json::to_vec(&snapshot)?;
    write_atomic(path, &bytes)?;
    let directory_path = parent_of(path).unwrap_or_else(|| Path::new("."));
    if let Ok(directory) = std::fs::File::open(directory_path) {
        let _ = directory.sync_all();
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn temp_path(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let ticks = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".tmp-{}-{ticks}-{next}", std::process::id()));
    PathBuf::from(temp)
}

#[cfg(not(target_arch = "wasm32"))]
fn create_temp(path: &Path) -> Result<(PathBuf, std::fs::File), StoreError> {
    for _ in 0..16 {
        let temp = temp_path(path);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temp) {
            Ok(file) => return Ok((temp, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(StoreError::Io(error)),
        }
    }
    Err(StoreError::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "unique registry snapshot temp file unavailable",
    )))
}

#[cfg(not(target_arch = "wasm32"))]
fn ensure_replaceable(path: &Path) -> Result<(), StoreError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(StoreError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "registry snapshot path is not a regular file",
            )))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(StoreError::Io(error)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    ensure_replaceable(path)?;
    let (temp, mut file) = create_temp(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(StoreError::Io(error));
    }
    let replaced = ensure_replaceable(path)
        .and_then(|()| std::fs::rename(&temp, path).map_err(StoreError::from));
    if let Err(error) = replaced {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::error::TrustError;
    use crate::manifest::{Manifest, Migration, ProductId, Surface, Version, WorkflowRef};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "erpx-catalog-store-race-{}-{next}",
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
        revoked: bool,
    }

    impl TrustPort for FakeTrust {
        fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
            let signer = manifest
                .signature
                .as_deref()
                .and_then(|signature| signature.strip_prefix("sig:"))
                .ok_or(TrustError::Unsigned)?;
            if self.revoked {
                return Err(TrustError::Revoked);
            }
            Ok(signer.to_string())
        }
    }

    fn product() -> ProductId {
        ProductId::new("external.example.kitchen").unwrap()
    }

    fn manifest() -> Manifest {
        Manifest {
            schema: 1,
            product_id: product(),
            owner: "kitchen-team".to_string(),
            publisher: "Example Kitchen Ltd".to_string(),
            version: Version::new(1, 4, 0),
            digest: "a".repeat(64),
            signature: Some("sig:test".to_string()),
            provides_api_major: 3,
            requires_api_major_min: 2,
            surfaces: vec![Surface::Standalone],
            permissions: Vec::new(),
            routes: vec!["/kitchen".to_string()],
            entrypoint: "/kitchen".to_string(),
            depends_on: Vec::new(),
            companies: Vec::new(),
            migration: Migration {
                id: "m1".to_string(),
                reversible: true,
            },
            default_workflow: None,
        }
    }

    fn manifest_at(version: Version, fill: char) -> Manifest {
        let mut manifest = manifest();
        manifest.version = version;
        manifest.digest = fill.to_string().repeat(64);
        manifest
    }

    fn enabled(registry: &mut Registry, trust: &FakeTrust, command_id: &str, manifest: Manifest) {
        let id = manifest.product_id.clone();
        registry.install(trust, command_id, manifest).unwrap();
        registry.enable(trust, &id).unwrap();
    }

    fn rolled_back(trust: &FakeTrust) -> Registry {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            trust,
            "install-1",
            manifest_at(Version::new(1, 3, 0), 'a'),
        );
        enabled(
            &mut registry,
            trust,
            "install-2",
            manifest_at(Version::new(1, 4, 0), 'b'),
        );
        enabled(
            &mut registry,
            trust,
            "install-3",
            manifest_at(Version::new(1, 5, 0), 'c'),
        );
        let target = registry.rollback_target(&product()).unwrap();
        registry
            .rollback_to(trust, "rollback-1", &product(), &target)
            .unwrap();
        registry
    }

    #[test]
    fn stale_writer_cannot_resurrect_revoked_entry() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let trust = FakeTrust { revoked: false };
        let mut registry = Registry::new(3);
        registry.add_module("pos", Version::new(3, 2, 0)).unwrap();
        registry.allow_permission("kitchen.read").unwrap();
        registry.allow_permission("kitchen.write").unwrap();
        registry.install(&trust, "install-1", manifest()).unwrap();
        registry.enable(&trust, &product()).unwrap();
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        let seed = FileStore::new(path.clone());
        seed.save(&registry).unwrap();

        let stale_store = FileStore::new(path.clone());
        let mut stale = stale_store.load().unwrap().unwrap();

        let revalidator = FileStore::new(path.clone());
        let pruned = revalidator
            .load_revalidated(&FakeTrust { revoked: true })
            .unwrap()
            .unwrap();
        assert_eq!(pruned.active_version(&product()), None);

        stale.allow_permission("kitchen.admin").unwrap();
        assert!(matches!(
            stale_store.save(&stale),
            Err(StoreError::StaleWrite)
        ));

        let reader = FileStore::new(path.clone());
        assert!(matches!(
            FileStore::new(path.clone()).save(&Registry::new(3)),
            Err(StoreError::StaleWrite)
        ));
        let mut current = reader.load().unwrap().unwrap();
        assert_eq!(current.active_version(&product()), None);
        current.allow_permission("kitchen.admin").unwrap();
        reader.save(&current).unwrap();
        let reloaded = reader.load().unwrap().unwrap();
        assert_eq!(reloaded.active_version(&product()), None);
    }

    #[test]
    fn stored_workflow_ref_change_fails_closed_on_load() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        let mut with_ref = manifest();
        with_ref.default_workflow = Some(WorkflowRef::new("kitchen-flow", 2).unwrap());
        let mut registry = Registry::new(3);
        registry.install(&trust, "install-1", with_ref).unwrap();
        registry.enable(&trust, &product()).unwrap();
        store.save(&registry).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(store.load().unwrap().is_some());

        let mut tampered: serde_json::Value = serde_json::from_str(&saved).unwrap();
        tampered["registry"]["products"]["external.example.kitchen"]["active"]
            ["default_workflow"]["version"] = serde_json::json!(3);
        std::fs::write(&path, tampered.to_string()).unwrap();
        assert!(matches!(store.load(), Err(StoreError::Corrupt(_))));

        let mut legacy: serde_json::Value = serde_json::from_str(&saved).unwrap();
        let record = &mut legacy["registry"]["products"]["external.example.kitchen"];
        record["staged_seal"]
            .as_object_mut()
            .unwrap()
            .remove("default_workflow");
        record["active_seal"]
            .as_object_mut()
            .unwrap()
            .remove("default_workflow");
        std::fs::write(&path, legacy.to_string()).unwrap();
        assert!(matches!(store.load(), Err(StoreError::Corrupt(_))));

        std::fs::write(&path, &saved).unwrap();
        assert_eq!(
            store.load().unwrap().unwrap().active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
    }

    #[test]
    fn save_without_rollbacks_writes_format_1_and_load_preserves_v1_bytes() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            &trust,
            "install-1",
            manifest_at(Version::new(1, 4, 0), 'a'),
        );
        store.save(&registry).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(value["format"], serde_json::json!(1));
        assert_eq!(
            store.load().unwrap().unwrap().active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);

        let mut legacy = value;
        legacy["registry"]
            .as_object_mut()
            .unwrap()
            .remove("rollbacks");
        let legacy = legacy.to_string();
        std::fs::write(&path, &legacy).unwrap();
        assert_eq!(
            store.load().unwrap().unwrap().active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), legacy);
    }

    #[test]
    fn save_with_rollbacks_writes_format_2_and_preserves_receipt() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            &trust,
            "install-1",
            manifest_at(Version::new(1, 3, 0), 'a'),
        );
        enabled(
            &mut registry,
            &trust,
            "install-2",
            manifest_at(Version::new(1, 4, 0), 'b'),
        );
        enabled(
            &mut registry,
            &trust,
            "install-3",
            manifest_at(Version::new(1, 5, 0), 'c'),
        );
        let target = registry.rollback_target(&product()).unwrap();
        let receipt = registry
            .rollback_to(&trust, "rollback-1", &product(), &target)
            .unwrap();
        store.save(&registry).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["format"], serde_json::json!(2));

        let mut loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.recorded_rollback("rollback-1"),
            Some((target.clone(), receipt.clone()))
        );
        assert_eq!(
            loaded.rollback_to(&trust, "rollback-1", &product(), &target),
            Ok(receipt)
        );
        assert_eq!(
            loaded.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            loaded.rollback_target(&product()).unwrap().version,
            Version::new(1, 3, 0)
        );
    }

    #[test]
    fn unsupported_format_is_rejected_and_format_2_without_rollbacks_loads() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            &trust,
            "install-1",
            manifest_at(Version::new(1, 4, 0), 'a'),
        );
        store.save(&registry).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();

        let mut future: serde_json::Value = serde_json::from_str(&saved).unwrap();
        future["format"] = serde_json::json!(2);
        std::fs::write(&path, future.to_string()).unwrap();
        assert_eq!(
            store.load().unwrap().unwrap().active_version(&product()),
            Some(Version::new(1, 4, 0))
        );

        let mut unsupported: serde_json::Value = serde_json::from_str(&saved).unwrap();
        unsupported["format"] = serde_json::json!(3);
        let unsupported = unsupported.to_string();
        std::fs::write(&path, &unsupported).unwrap();
        assert!(matches!(store.load(), Err(StoreError::Format(3))));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), unsupported);
    }

    #[test]
    fn genuine_v1_loads_and_stays_format_1() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            &trust,
            "install-1",
            manifest_at(Version::new(1, 4, 0), 'a'),
        );
        store.save(&registry).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["format"], serde_json::json!(1));
        value["registry"]
            .as_object_mut()
            .unwrap()
            .remove("rollbacks");
        std::fs::write(&path, value.to_string()).unwrap();

        let mut loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        assert!(loaded.recorded_rollback("rollback-1").is_none());
        loaded.allow_permission("kitchen.read").unwrap();
        store.save(&loaded).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["format"], serde_json::json!(1));
    }

    #[test]
    fn format_1_with_rollbacks_is_rejected() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        store.save(&rolled_back(&trust)).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        let mut tampered: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(tampered["format"], serde_json::json!(2));
        tampered["format"] = serde_json::json!(1);
        let tampered = tampered.to_string();
        std::fs::write(&path, &tampered).unwrap();

        assert!(matches!(store.load(), Err(StoreError::Corrupt(_))));
        assert!(matches!(
            store.save(&Registry::new(3)),
            Err(StoreError::Corrupt(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), tampered);

        std::fs::write(&path, &saved).unwrap();
        let restored = store.load().unwrap().unwrap();
        assert!(restored.recorded_rollback("rollback-1").is_some());
    }

    #[test]
    fn format_stays_2_after_rollback_purge() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        store.save(&rolled_back(&trust)).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["format"], serde_json::json!(2));

        let mut loaded = store.load().unwrap().unwrap();
        loaded.uninstall(&product(), true).unwrap();
        assert!(loaded.recorded_rollback("rollback-1").is_none());
        store.save(&loaded).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["format"], serde_json::json!(2));
        assert_eq!(saved["registry"]["rollbacks"], serde_json::json!({}));

        let mut loaded = store.load().unwrap().unwrap();
        loaded.allow_permission("kitchen.read").unwrap();
        store.save(&loaded).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["format"], serde_json::json!(2));
    }

    #[test]
    fn revalidated_write_keeps_format_2() {
        let tmp = TempDir::new();
        let path = tmp.path().join("registry.json");
        let store = FileStore::new(path.clone());
        let trust = FakeTrust { revoked: false };
        store.save(&rolled_back(&trust)).unwrap();

        let mut loaded = store.load().unwrap().unwrap();
        loaded.uninstall(&product(), true).unwrap();
        enabled(
            &mut loaded,
            &trust,
            "install-4",
            manifest_at(Version::new(1, 4, 0), 'a'),
        );
        store.save(&loaded).unwrap();

        let pruned = store
            .load_revalidated(&FakeTrust { revoked: true })
            .unwrap()
            .unwrap();
        assert_eq!(pruned.active_version(&product()), None);
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["format"], serde_json::json!(2));
        let reloaded = store.load().unwrap().unwrap();
        assert!(reloaded.recorded_rollback("rollback-1").is_none());
    }
}
