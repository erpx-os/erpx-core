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

#[derive(Debug)]
pub enum StoreError {
    Corrupt(String),
    Format(u32),
    Io(std::io::Error),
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
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Corrupt(_) | Self::Format(_) => None,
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
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(StoreError::Io(error)),
        };
        let snapshot: Snapshot<Registry> = serde_json::from_slice(&bytes)?;
        if snapshot.format != FORMAT {
            return Err(StoreError::Format(snapshot.format));
        }
        snapshot.registry.validate()?;
        Ok(Some(snapshot.registry))
    }

    fn save(&self, registry: &Registry) -> Result<(), StoreError> {
        registry.validate()?;
        let snapshot = Snapshot {
            format: FORMAT,
            registry,
        };
        let bytes = serde_json::to_vec(&snapshot)?;
        let parent = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        if let Some(parent) = parent {
            std::fs::create_dir_all(parent)?;
        }
        let temp = temp_path(&self.path);
        let result = write_atomic(&temp, &self.path, &bytes);
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        result?;
        if let Some(parent) = parent
            && let Ok(directory) = std::fs::File::open(parent)
        {
            let _ = directory.sync_all();
        }
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn temp_path(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".tmp-{}-{next}", std::process::id()));
    PathBuf::from(temp)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_atomic(temp: &Path, path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(temp, path)?;
    Ok(())
}
