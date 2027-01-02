//! Owner-local snapshot of the retained TS native-service *child*
//! profile verification (`readAttestation` child branch in
//! `adapters/engineering-verification.ts`, descriptor produced by
//! `scripts/testing/engineering/native-service-child.ts`).
//!
//! On top of the sealed gateway attestation (captured separately by
//! `capture_attested_native_roster_snapshot`), the child profile
//! additionally requires, all fail-closed:
//!
//! * a present native roster and a release `scope` of exactly
//!   `isolated-engineering-service-only` (checked by the caller from
//!   the bounded attestation, as retained);
//! * a declared `nativeServiceChildSha256` seal matching the private
//!   descriptor file (`readPrivateNativeRoster`: regular file, no
//!   symlink, mode `0600`, owner uid, ≤ 16384 bytes, canonical path,
//!   size/mtime/ctime unchanged across the read);
//! * descriptor fields `version===1`, `appId==="service"`,
//!   `port===3213`, `gatewayPort===3104`, `run`, `sourceFingerprint`
//!   and `fileManifestSha256` bound to the attestation, a 32-hex
//!   `nonce`, and `ERPX_ENGINEERING_SERVICE_NONCE` equal to it;
//! * the service entry recheck: `release/apps/service/entry.mjs`
//!   canonical, this process's entry argument (`process.argv[1]` in
//!   TS; the caller supplies the equivalent invoked-entry string)
//!   equal and canonical to it, both resource roots resolving to the
//!   release directory, and the entry bytes hashing to the
//!   `apps/service/entry.mjs` manifest entry.
//!
//! Inputs are facts, not authority: a snapshot proves only that the
//! on-disk descriptor/entry state matched at capture time. Callers
//! retain the snapshot and recheck with [`NativeServiceChildSnapshot::require_current`]
//! exactly as the roster snapshot precedent does.
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// TS `readPrivateNativeRoster` size bound.
const MAX_DESCRIPTOR_BYTES: u64 = 16384;
/// Same bounded budget as the attestation capture (16 MiB).
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

fn hexadecimal(value: &str, length: usize) -> bool {
    value.chars().count() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The retained TS attestation only accepts the exact private run
/// directory (`.runtime/browser/<run>`), as the roster capture does.
fn run_directory(directory: &Path, run: &str) -> bool {
    if !hexadecimal(run, 12) {
        return false;
    }
    let (Some(name), Some(browser), Some(runtime)) = (
        directory.file_name().and_then(|name| name.to_str()),
        directory.parent(),
        directory.parent().and_then(|parent| parent.parent()),
    ) else {
        return false;
    };
    name == run
        && browser.file_name().and_then(|name| name.to_str()) == Some("browser")
        && runtime.file_name().and_then(|name| name.to_str()) == Some(".runtime")
}

/// TS `readPrivateNativeRoster` (unix): open `O_NOFOLLOW` (plus
/// `O_NONBLOCK` so a FIFO can never hang the read — the regular-file
/// check still rejects it), fstat/lstat identity, mode `0600`, owner
/// uid, size bound, canonical-path equality, exact-length read on
/// the held descriptor, and size/mtime/ctime unchanged afterwards.
/// Any deviation is `None`, exactly as retained.
#[cfg(unix)]
fn private_descriptor_bytes(path: &Path) -> Option<Vec<u8>> {
    use nix::{
        fcntl::{OFlag, open},
        sys::stat::Mode,
        unistd::getuid,
    };
    use std::os::unix::fs::MetadataExt;
    let fd = open(
        path,
        OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let mut file = std::fs::File::from(fd);
    let before = file.metadata().ok()?;
    let named = std::fs::symlink_metadata(path).ok()?;
    if !before.is_file()
        || named.file_type().is_symlink()
        || before.dev() != named.dev()
        || before.ino() != named.ino()
        || before.mode() & 0o777 != 0o600
        || before.uid() != getuid().as_raw()
        || before.len() > MAX_DESCRIPTOR_BYTES
        || std::fs::canonicalize(path).ok()? != path
    {
        return None;
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(before.len().saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    let after = file.metadata().ok()?;
    if bytes.len() as u64 != before.len()
        || after.len() != before.len()
        || after.mtime() != before.mtime()
        || after.mtime_nsec() != before.mtime_nsec()
        || after.ctime() != before.ctime()
        || after.ctime_nsec() != before.ctime_nsec()
    {
        return None;
    }
    Some(bytes)
}

#[cfg(not(unix))]
fn private_descriptor_bytes(_path: &Path) -> Option<Vec<u8>> {
    None
}

/// Bounded regular-file read for the re-read manifest (the retained
/// `readFileSync` on the already-canonical manifest path, capped at
/// the same 16 MiB budget as every other capture here).
fn bounded_file_bytes(path: &Path, maximum: u64) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= maximum).then_some(bytes)
}

/// Streaming SHA-256 of a regular file (the retained
/// `createHash('sha256').update(readFileSync(entry))` digest,
/// without materialising the entry).
fn file_sha256(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hex::encode(hasher.finalize()))
}

/// A verified native-service child descriptor observation. All
/// bindings are retained from the capture so `require_current` can
/// re-observe the identical state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeServiceChildSnapshot {
    directory: PathBuf,
    seal: String,
    run: String,
    source_fingerprint: String,
    file_manifest_sha256: String,
    nonce: String,
    resource_root: String,
    repository_root: String,
    entry_argv1: String,
}

impl NativeServiceChildSnapshot {
    /// The descriptor nonce matched against
    /// `ERPX_ENGINEERING_SERVICE_NONCE` at capture time.
    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    /// Re-observe the private descriptor, nonce bindings, resource
    /// roots and entry manifest exactly as captured.
    pub fn require_current(&self) -> bool {
        capture_native_service_child_snapshot_inner(
            &self.directory,
            &self.seal,
            &self.run,
            &self.source_fingerprint,
            &self.file_manifest_sha256,
            Some(&self.nonce),
            Some(&self.resource_root),
            Some(&self.repository_root),
            Some(&self.entry_argv1),
        )
        .as_ref()
            == Some(self)
    }
}

/// Capture one native-service child verification on `directory`
/// (the canonical `.runtime/browser/<run>` directory, already
/// resolved by the caller exactly as the TS child branch requires
/// `resolve(input) === realpath(input)`).
///
/// * `seal` is the attestation's declared `nativeServiceChildSha256`;
/// * `env_nonce` is `ERPX_ENGINEERING_SERVICE_NONCE`;
/// * `resource_root` / `repository_root` are
///   `ERPX_RESOURCE_ROOT` / `ERPX_REPOSITORY_ROOT`;
/// * `entry_argv1` is this process's invoked-entry argument (TS
///   `process.argv[1]`): composition supplies the string the process
///   was launched with as its entry; `None` never verifies, exactly
///   as a missing/short `argv` does in TS.
#[allow(clippy::too_many_arguments)]
pub fn capture_native_service_child_snapshot(
    directory: &Path,
    seal: &str,
    run: &str,
    source_fingerprint: &str,
    file_manifest_sha256: &str,
    env_nonce: Option<&str>,
    resource_root: Option<&str>,
    repository_root: Option<&str>,
    entry_argv1: Option<&str>,
) -> Option<NativeServiceChildSnapshot> {
    capture_native_service_child_snapshot_inner(
        directory,
        seal,
        run,
        source_fingerprint,
        file_manifest_sha256,
        env_nonce,
        resource_root,
        repository_root,
        entry_argv1,
    )
}

#[allow(clippy::too_many_arguments)]
fn capture_native_service_child_snapshot_inner(
    directory: &Path,
    seal: &str,
    run: &str,
    source_fingerprint: &str,
    file_manifest_sha256: &str,
    env_nonce: Option<&str>,
    resource_root: Option<&str>,
    repository_root: Option<&str>,
    entry_argv1: Option<&str>,
) -> Option<NativeServiceChildSnapshot> {
    if !hexadecimal(seal, 64)
        || !hexadecimal(run, 12)
        || !hexadecimal(source_fingerprint, 64)
        || !hexadecimal(file_manifest_sha256, 64)
    {
        return None;
    }
    let directory = std::fs::canonicalize(directory).ok()?;
    if !run_directory(&directory, run) {
        return None;
    }
    let release = directory.join("release");
    if std::fs::canonicalize(&release).ok()? != release {
        return None;
    }
    let descriptor_bytes = private_descriptor_bytes(&directory.join("native-service-child.json"))?;
    if hex::encode(Sha256::digest(&descriptor_bytes)) != seal {
        return None;
    }
    let descriptor: serde_json::Value = serde_json::from_slice(&descriptor_bytes).ok()?;
    let number = |key: &str| descriptor.get(key).and_then(serde_json::Value::as_f64);
    let text = |key: &str| descriptor.get(key).and_then(serde_json::Value::as_str);
    if number("version") != Some(1.0)
        || text("appId") != Some("service")
        || number("port") != Some(3213.0)
        || number("gatewayPort") != Some(3104.0)
        || text("run") != Some(run)
        || text("sourceFingerprint") != Some(source_fingerprint)
        || text("fileManifestSha256") != Some(file_manifest_sha256)
    {
        return None;
    }
    let nonce = text("nonce")?;
    if !hexadecimal(nonce, 32) || env_nonce != Some(nonce) {
        return None;
    }
    let entry = release.join("apps/service/entry.mjs");
    if std::fs::canonicalize(&entry).ok()? != entry {
        return None;
    }
    let entry_argv1 = entry_argv1?;
    if entry_argv1 != entry.to_str()? || std::fs::canonicalize(entry_argv1).ok()? != entry {
        return None;
    }
    let release_text = release.to_str()?;
    let mut roots = Vec::with_capacity(2);
    for root in [resource_root, repository_root] {
        let root = root?;
        let allowed = root == release_text || root == format!("{release_text}/");
        if !allowed || std::fs::canonicalize(root).ok()? != release {
            return None;
        }
        roots.push(root.to_owned());
    }
    let manifest_path = release.join("release-files.json");
    if std::fs::canonicalize(&manifest_path).ok()? != manifest_path {
        return None;
    }
    let manifest_bytes = bounded_file_bytes(&manifest_path, MAX_MANIFEST_BYTES)?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes).ok()?;
    let entry_digest = manifest
        .get("apps/service/entry.mjs")
        .and_then(serde_json::Value::as_str)?;
    if !hexadecimal(entry_digest, 64) || file_sha256(&entry)? != entry_digest {
        return None;
    }
    Some(NativeServiceChildSnapshot {
        directory,
        seal: seal.to_owned(),
        run: run.to_owned(),
        source_fingerprint: source_fingerprint.to_owned(),
        file_manifest_sha256: file_manifest_sha256.to_owned(),
        nonce: nonce.to_owned(),
        resource_root: roots[0].clone(),
        repository_root: roots[1].clone(),
        entry_argv1: entry_argv1.to_owned(),
    })
}
