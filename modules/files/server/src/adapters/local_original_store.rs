use std::{fs::File, io::Read, path::Path, sync::Arc};

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use nix::{
    errno::Errno,
    fcntl::{OFlag, open, openat},
    sys::stat::Mode,
    unistd::{UnlinkatFlags, unlinkat},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::{
    application::canonical_original::{OriginalByteStore, OriginalDestructionStore},
    domain::canonical_original::{ORIGINAL_LIMIT, is_checksum},
};

/// Read-only compatibility with the immutable version/current.json disk format.
/// All paths beneath the opened root are fixed hashes or validated UUIDs; each
/// component is opened relative to a descriptor with O_NOFOLLOW.
#[derive(Clone)]
pub struct LocalOriginalStore {
    root: Arc<File>,
    readers: Arc<Semaphore>,
}

impl LocalOriginalStore {
    pub fn open(root: &Path, max_readers: usize) -> Result<Self, BusinessError> {
        if !root.is_absolute() || !(1..=16).contains(&max_readers) {
            return Err(storage_failure());
        }
        let root = open(
            root,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| storage_failure())?;
        Ok(Self {
            root: Arc::new(File::from(root)),
            readers: Arc::new(Semaphore::new(max_readers)),
        })
    }
}

impl OriginalByteStore for LocalOriginalStore {
    async fn read_verified(
        &self,
        key: &str,
        size: usize,
        checksum: &str,
        limit: usize,
    ) -> Result<Vec<u8>, BusinessError> {
        if key.is_empty()
            || key.len() > 4096
            || key.contains('\0')
            || key
                .split(['/', '\\'])
                .any(|part| part == "." || part == "..")
            || size == 0
            || limit == 0
            || limit > ORIGINAL_LIMIT
            || size > limit
            || !is_checksum(checksum)
        {
            return Err(storage_failure());
        }
        let permit = self
            .readers
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| storage_failure())?;
        let root = self.root.clone();
        let key = key.to_owned();
        let checksum = checksum.to_owned();
        // The permit moves into the blocking task: cancellation of its async
        // caller cannot release admission while disk I/O is still in progress.
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            read_file(&root, &key, size, &checksum)
        })
        .await
        .map_err(|_| storage_failure())?
    }
}

impl LocalOriginalStore {
    /// Deletes every object named by `keys` from the opened root. Mirrors TS
    /// `LocalFileStore.destroyPreserved` (`filesystem.ts:102`): each key maps
    /// to `sha256(key)` beneath the root and is removed with `force`
    /// semantics, so an already-deleted key succeeds (replay-safe). All keys
    /// are validated with the read path's checks before any byte is removed;
    /// a nested entry inside an object directory fails closed instead of
    /// being removed by guess.
    pub async fn destroy_preserved(&self, keys: &[String]) -> Result<(), BusinessError> {
        if keys.iter().any(|key| !valid_key(key)) {
            return Err(storage_failure());
        }
        let root = self.root.clone();
        let keys = keys.to_vec();
        tokio::task::spawn_blocking(move || {
            for key in &keys {
                destroy_object(&root, key)?;
            }
            Ok(())
        })
        .await
        .map_err(|_| storage_failure())?
    }
}

impl OriginalDestructionStore for LocalOriginalStore {
    async fn destroy_preserved(&self, keys: &[String]) -> Result<(), BusinessError> {
        LocalOriginalStore::destroy_preserved(self, keys).await
    }
}

#[derive(Deserialize)]
struct Manifest {
    key: String,
    version: String,
    size: usize,
    etag: String,
}

fn read_file(
    root: &File,
    key: &str,
    size: usize,
    checksum: &str,
) -> Result<Vec<u8>, BusinessError> {
    let directory = hex::encode(Sha256::digest(key.as_bytes()));
    let directory = openat(
        root,
        directory.as_str(),
        OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| storage_failure())?;
    let manifest = openat(
        &directory,
        "current.json",
        OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK,
        Mode::empty(),
    )
    .map_err(|_| storage_failure())?;
    let manifest = File::from(manifest);
    let meta = manifest.metadata().map_err(|_| storage_failure())?;
    if !meta.is_file() || meta.len() > 65536 {
        return Err(storage_failure());
    }
    let mut serialized = Vec::new();
    manifest
        .take(65537)
        .read_to_end(&mut serialized)
        .map_err(|_| storage_failure())?;
    if serialized.len() > 65536 {
        return Err(storage_failure());
    }
    let manifest: Manifest = serde_json::from_slice(&serialized).map_err(|_| storage_failure())?;
    if manifest.key != key
        || manifest.size != size
        || manifest.etag != checksum
        || !valid_version(&manifest.version)
    {
        return Err(storage_failure());
    }
    let bytes = openat(
        &directory,
        manifest.version.as_str(),
        OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK,
        Mode::empty(),
    )
    .map_err(|_| storage_failure())?;
    let mut bytes = File::from(bytes);
    let meta = bytes.metadata().map_err(|_| storage_failure())?;
    if !meta.is_file() || meta.len() != size as u64 {
        return Err(storage_failure());
    }
    let mut result = vec![0; size];
    bytes
        .read_exact(&mut result)
        .map_err(|_| storage_failure())?;
    // Detect a body that grew after metadata without growing the bounded buffer.
    let mut extra = [0u8; 1];
    if bytes.read(&mut extra).map_err(|_| storage_failure())? != 0
        || hex::encode(Sha256::digest(&result)) != checksum
    {
        return Err(storage_failure());
    }
    Ok(result)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 4096
        && !key.contains('\0')
        && !key
            .split(['/', '\\'])
            .any(|part| part == "." || part == "..")
}

fn destroy_object(root: &File, key: &str) -> Result<(), BusinessError> {
    let directory = hex::encode(Sha256::digest(key.as_bytes()));
    let object_dir = match openat(
        root,
        directory.as_str(),
        OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    ) {
        Ok(dir) => File::from(dir),
        // Replay: `rm(..., {force:true})` succeeds when the object is gone.
        Err(Errno::ENOENT) => return Ok(()),
        Err(_) => return Err(storage_failure()),
    };
    let mut listing = nix::dir::Dir::openat(
        &object_dir,
        ".",
        OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| storage_failure())?;
    let mut names = Vec::new();
    for entry in listing.iter() {
        let entry = entry.map_err(|_| storage_failure())?;
        let name = entry.file_name().to_str().map_err(|_| storage_failure())?;
        if name == "." || name == ".." {
            continue;
        }
        if names.len() >= 64 {
            return Err(storage_failure());
        }
        names.push(name.to_owned());
    }
    drop(listing);
    // Fail closed before removing anything when an entry is not a plain
    // file (directory, symlink, fifo, ...): destruction never partially
    // deletes an object shape it cannot prove.
    for name in &names {
        let entry = openat(
            &object_dir,
            name.as_str(),
            OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| storage_failure())?;
        let entry = File::from(entry);
        if !entry
            .metadata()
            .map_err(|_| storage_failure())?
            .is_file()
        {
            return Err(storage_failure());
        }
    }
    for name in &names {
        match unlinkat(&object_dir, name.as_str(), UnlinkatFlags::NoRemoveDir) {
            Ok(()) | Err(Errno::ENOENT) => (),
            Err(_) => return Err(storage_failure()),
        }
    }
    object_dir.sync_all().map_err(|_| storage_failure())?;
    match unlinkat(root, directory.as_str(), UnlinkatFlags::RemoveDir) {
        Ok(()) | Err(Errno::ENOENT) => (),
        Err(_) => return Err(storage_failure()),
    }
    root.sync_all().map_err(|_| storage_failure())
}

fn valid_version(version: &str) -> bool {
    version.len() == 36
        && version.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}
fn storage_failure() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_ORIGINAL_STORAGE",
        "The verified private file is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[tokio::test]
    async fn destroy_preserved_is_replay_safe_and_removes_bytes() {
        let root_dir = tempfile::tempdir().unwrap();
        let key = "legal/item/source.pdf";
        let bytes = b"%PDF-synthetic";
        let checksum = hex::encode(Sha256::digest(bytes));
        let version = uuid::Uuid::new_v4().to_string();
        let hash = hex::encode(Sha256::digest(key.as_bytes()));
        let object_dir = root_dir.path().join(&hash);
        std::fs::create_dir(&object_dir).unwrap();
        std::fs::write(object_dir.join(&version), bytes).unwrap();
        let manifest = format!(
            "{{\"key\":{key:?},\"version\":{version:?},\"size\":{},\"etag\":{checksum:?}}}",
            bytes.len()
        );
        std::fs::File::create(object_dir.join("current.json"))
            .unwrap()
            .write_all(manifest.as_bytes())
            .unwrap();

        let store = LocalOriginalStore::open(root_dir.path(), 1).unwrap();
        // Missing key destroys successfully (TS `rm force` semantics).
        store
            .destroy_preserved(&["legal/item/missing.pdf".to_owned()])
            .await
            .unwrap();
        assert_eq!(
            store
                .read_verified(key, bytes.len(), &checksum, ORIGINAL_LIMIT)
                .await
                .unwrap(),
            bytes
        );
        store
            .destroy_preserved(&[key.to_owned()])
            .await
            .unwrap();
        assert!(!object_dir.exists());
        assert!(
            store
                .read_verified(key, bytes.len(), &checksum, ORIGINAL_LIMIT)
                .await
                .is_err()
        );
        // Replay of the same destruction succeeds.
        store.destroy_preserved(&[key.to_owned()]).await.unwrap();
        // An unprovable nested entry fails closed and nothing is removed.
        std::fs::create_dir_all(object_dir.join("nested")).unwrap();
        std::fs::write(object_dir.join("nested/body"), bytes).unwrap();
        assert!(
            store
                .destroy_preserved(&[key.to_owned()])
                .await
                .is_err()
        );
        assert!(object_dir.join("nested/body").exists());
        assert!(
            store
                .destroy_preserved(&["../escape".to_owned()])
                .await
                .is_err()
        );
    }
}

impl LocalOriginalStore {
    /// Manifest facts for one key without reading the object bytes:
    /// `Ok(None)` when no manifest exists (the TS `manifest()` null
    /// outcome), the `(size, etag)` pair otherwise. Validation mirrors
    /// `read_file`: key match, version shape, size bound, checksum
    /// shape; anything else is a storage fault.
    pub async fn head(&self, key: &str) -> Result<Option<(usize, String)>, BusinessError> {
        if !valid_key(key) {
            return Err(storage_failure());
        }
        let permit = self
            .readers
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| storage_failure())?;
        let root = self.root.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            head_manifest(&root, &key)
        })
        .await
        .map_err(|_| storage_failure())?
    }
}

fn head_manifest(root: &File, key: &str) -> Result<Option<(usize, String)>, BusinessError> {
    let directory = hex::encode(Sha256::digest(key.as_bytes()));
    let directory = match openat(
        root,
        directory.as_str(),
        OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    ) {
        Ok(directory) => File::from(directory),
        Err(Errno::ENOENT) => return Ok(None),
        Err(_) => return Err(storage_failure()),
    };
    let manifest = match openat(
        &directory,
        "current.json",
        OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK,
        Mode::empty(),
    ) {
        Ok(manifest) => File::from(manifest),
        Err(Errno::ENOENT) => return Ok(None),
        Err(_) => return Err(storage_failure()),
    };
    let meta = manifest.metadata().map_err(|_| storage_failure())?;
    if !meta.is_file() || meta.len() > 65536 {
        return Err(storage_failure());
    }
    let mut serialized = Vec::new();
    manifest
        .take(65537)
        .read_to_end(&mut serialized)
        .map_err(|_| storage_failure())?;
    if serialized.len() > 65536 {
        return Err(storage_failure());
    }
    let manifest: Manifest = serde_json::from_slice(&serialized).map_err(|_| storage_failure())?;
    if manifest.key != key
        || !valid_version(&manifest.version)
        || manifest.size > ORIGINAL_LIMIT
        || !is_checksum(&manifest.etag)
    {
        return Err(storage_failure());
    }
    Ok(Some((manifest.size, manifest.etag)))
}

