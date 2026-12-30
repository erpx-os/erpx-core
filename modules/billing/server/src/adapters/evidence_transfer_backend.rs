//! Owner-local backend for `billing_evidence_transfer_router`.
//!
//! The HTTP ingress owns transport facts only; this adapter owns the
//! composition binding: session resolution, the serializable Control unit
//! over the existing `PgBillingEvidenceTransfer` repository, the object
//! byte store, scanner readiness gates and content detection.
//!
//! Binding map for the lead (one line per registered Holding target):
//! - `session`: [`HeaderBillingEvidenceSessionPort`] reads the private
//!   gateway's verified-session headers (`x-erpx-context-user`,
//!   `x-erpx-context-assignment`, `x-erpx-platform-role`, optional
//!   `x-erpx-context-expires-at`); the gateway maps the session cookie to
//!   those headers exactly as in the Executive evidence wave-2 binding.
//! - `pool`: `DatabasePool` for the Control database; each command runs in
//!   one serializable `PgUnitOfWork::run_once` unit (upload has an external
//!   byte-store effect, so the callback must never replay).
//! - `byte_store`: [`FilesystemEvidenceByteStore::new`] rooted at the
//!   deployment data dir (`files/platform-billing`, mirroring the retained
//!   TS `billingEvidenceStore` local root); create-only put, sha256 head.
//!   [`InMemoryEvidenceByteStore`] is for tests only.
//! - `scanner` / `intake`: [`ClamdBillingEvidenceScanner::from_env`]
//!   (ClamAV `PING`/`VERSION` over `ERPX_CLAMD_SOCKET` plus definition-age
//!   check in `ERPX_CLAMAV_DATABASE_DIR`, mirroring the files crate) behind
//!   [`BillingEvidenceIntake::environment`], which also reads the
//!   `ERPX_ATTACHMENTS_V2` / `ERPX_ATTACHMENTS_READ_ONLY` /
//!   `ERPX_ATTACHMENT_UPLOAD_FREEZE` gates live and runs real
//!   PDF/PNG/JPEG signature detection ([`detect_evidence_media_type`]).
//!
//! `BillingEvidenceTransferBackend::new(holding, pool, Arc::new(HeaderBillingEvidenceSessionPort),
//! Arc::new(FilesystemEvidenceByteStore::new(root)),
//! Arc::new(BillingEvidenceIntake::environment(Arc::new(ClamdBillingEvidenceScanner::from_env()?))))`
//! is the real binding. [`BillingEvidenceTransferBackend::fail_closed`]
//! remains the unbound placeholder: it resolves no session, opens no unit
//! of work and accepts no bytes, so an unwired target answers 503.
use crate::adapters::evidence_transfer_http::{
    BillingEvidenceDownloadHttpRequest, BillingEvidenceDownloadHttpResponse,
    BillingEvidenceTransferHttpBackend, BillingEvidenceTransferHttpFuture,
    BillingEvidenceUploadHttpRequest, BillingEvidenceUploadHttpResponse,
};
use crate::adapters::evidence_transfer_postgres::PgBillingEvidenceTransfer;
use crate::application::BillingFuture;
use crate::application::evidence_transfer::{
    DownloadOutcome, DownloadPreparation, EvidenceByteStore, EvidenceIntakePorts,
    FailClosedEvidenceIntake, UnavailableEvidenceByteStore, UploadPreparation, fetch_download,
    finish_download, prepare_download, prepare_upload, retain_upload, store_upload,
};
use crate::domain::actor::BillingActor;
use crate::domain::command::request_invalid;
use crate::domain::evidence_transfer::evidence_store_unavailable;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::malware_scan::{ClamScan, MalwareScanPort};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, FailureKind, HoldingId, TimestampMillis, UserId,
};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_EVIDENCE_BACKEND_UNAVAILABLE",
        "The native Billing evidence backend is unavailable.",
    )
}

fn session_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_EVIDENCE_SESSION_UNAVAILABLE",
        "The native Billing evidence session is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => backend_unavailable(),
    }
}

fn download_response(
    outcome: DownloadOutcome,
) -> Result<BillingEvidenceDownloadHttpResponse, BusinessError> {
    match outcome {
        DownloadOutcome::Allowed(payload) => Ok(BillingEvidenceDownloadHttpResponse {
            bytes: payload.bytes,
            mime: payload.mime,
            filename: payload.filename,
        }),
        DownloadOutcome::Denied(error) => Err(error),
    }
}

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    TimestampMillis::new(millis)
}

/// Session port: composition verifies the platform session from the request
/// headers and returns the current Billing actor for the exact target
/// Holding. The fail-closed default resolves nobody (503).
pub trait BillingEvidenceSessionPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        target: &'a HoldingId,
    ) -> BillingEvidenceTransferHttpFuture<'a, BillingActor>;
}

/// Fail-closed session port used until composition binds session verification.
pub struct FailClosedBillingEvidenceSessionPort;

impl BillingEvidenceSessionPort for FailClosedBillingEvidenceSessionPort {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _target: &'a HoldingId,
    ) -> BillingEvidenceTransferHttpFuture<'a, BillingActor> {
        Box::pin(async { Err(session_unavailable()) })
    }
}

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_EXPIRES_AT: HeaderName = HeaderName::from_static("x-erpx-context-expires-at");
const PLATFORM_ROLE: HeaderName = HeaderName::from_static("x-erpx-platform-role");

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in before using Billing evidence.",
    )
}

/// Real session port for the private native router.
///
/// The private gateway admits the request only after verifying the platform
/// session and maps it to bounded headers, exactly like the Executive
/// evidence wave-2 binding (`x-erpx-context-user`): user, assignment and
/// Platform role are required, single-valued and length-bounded;
/// `x-erpx-context-expires-at` (epoch milliseconds) is optional. A request
/// without mapped session facts is unauthenticated; duplicates or malformed
/// values are invalid. The actor is bound to the backend's exact target
/// Holding and marked Platform, so the owner policy in
/// `domain::actor` remains the only authority gate downstream.
pub struct HeaderBillingEvidenceSessionPort;

impl BillingEvidenceSessionPort for HeaderBillingEvidenceSessionPort {
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        target: &'a HoldingId,
    ) -> BillingEvidenceTransferHttpFuture<'a, BillingActor> {
        let resolved = (|| -> Result<BillingActor, BusinessError> {
            let user = unique_header(headers, CONTEXT_USER)?
                .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                .ok_or_else(sign_in_required)?;
            let assignment = unique_header(headers, CONTEXT_ASSIGNMENT)?
                .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                .ok_or_else(sign_in_required)?;
            let role = unique_header(headers, PLATFORM_ROLE)?
                .filter(|value| !value.is_empty() && value.chars().count() <= 64)
                .ok_or_else(sign_in_required)?;
            let expires_at = match unique_header(headers, CONTEXT_EXPIRES_AT)? {
                Some(value) => Some(value.parse::<i64>().map_err(|_| request_invalid())?),
                None => None,
            };
            Ok(BillingActor {
                user_id: UserId::new(user).map_err(|_| request_invalid())?,
                assignment_id: AssignmentId::new(assignment).map_err(|_| request_invalid())?,
                holding_id: Some(target.clone()),
                platform: true,
                role: role.to_owned(),
                expires_at,
            })
        })();
        Box::pin(async move { resolved })
    }
}

/// Scanner port: composition reports whether the malware scanner is healthy
/// with current signatures. The fail-closed default is never ready, which
/// the application maps to `ATTACHMENT_SCANNER_UNAVAILABLE` (503).
pub trait BillingEvidenceScannerPort: Send + Sync {
    fn ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError>;
}

/// Fail-closed scanner port used until composition binds the scanner service.
pub struct FailClosedBillingEvidenceScannerPort;

impl BillingEvidenceScannerPort for FailClosedBillingEvidenceScannerPort {
    fn ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
        Box::pin(async { Ok(false) })
    }
}

const DEFAULT_CLAMAV_MAX_DEFINITION_AGE_MS: i64 = 24 * 60 * 60_000;
const DEFAULT_CLAMAV_COMMAND_TIMEOUT_MS: u64 = 5_000;

fn clamd_configuration() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CLAMD_CONFIGURATION",
        "The private malware scanner is unavailable.",
    )
}

pub(crate) fn malware_scan_failure(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        match code {
            "CLAMAV_DEFINITIONS_MISSING" | "CLAMAV_DEFINITIONS_STALE"
            | "CLAMAV_DEFINITIONS_INVALID" => code,
            "CLAMSCAN_CONFIGURATION" => "CLAMD_CONFIGURATION",
            "CLAMSCAN_SCAN_RESPONSE" => "CLAMD_SCAN_RESPONSE",
            _ => "CLAMD_UNAVAILABLE",
        },
        "The private malware scanner is unavailable.",
    )
}

/// Deployment configuration for the owner-local ClamAV readiness port.
/// Bounds mirror the files crate `ClamAvConfig` validation.
#[derive(Clone, Debug)]
pub struct ClamdBillingEvidenceConfig {
    pub socket: PathBuf,
    pub database_directory: PathBuf,
    pub maximum_definition_age_ms: i64,
    pub command_timeout_ms: u64,
}

impl ClamdBillingEvidenceConfig {
    pub fn new(
        socket: impl Into<PathBuf>,
        database_directory: impl Into<PathBuf>,
        maximum_definition_age_ms: i64,
        command_timeout_ms: u64,
    ) -> Result<Self, BusinessError> {
        let config = Self {
            socket: socket.into(),
            database_directory: database_directory.into(),
            maximum_definition_age_ms,
            command_timeout_ms,
        };
        if !config.socket.is_absolute()
            || !config.database_directory.is_absolute()
            || config.maximum_definition_age_ms < 60_000
            || !(25..=5_000).contains(&config.command_timeout_ms)
        {
            return Err(clamd_configuration());
        }
        Ok(config)
    }

    /// Environment binding mirroring [`ClamdBillingEvidenceScanner::from_env`]
    /// for composition that needs the config itself (scan execution).
    pub fn from_env() -> Result<Self, BusinessError> {
        let socket = std::env::var("ERPX_CLAMD_SOCKET").map_err(|_| clamd_configuration())?;
        let database_directory =
            std::env::var("ERPX_CLAMAV_DATABASE_DIR").map_err(|_| clamd_configuration())?;
        Self::new(
            socket,
            database_directory,
            env_definition_age_ms(std::env::var("ERPX_CLAMAV_MAX_DEFINITION_AGE_MS").ok()),
            bounded_env_timeout_ms(std::env::var("ERPX_CLAMD_COMMAND_TIMEOUT_MS").ok()),
        )
    }
}

fn bounded_env_timeout_ms(value: Option<String>) -> u64 {
    value
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|ms| (25..=DEFAULT_CLAMAV_COMMAND_TIMEOUT_MS).contains(ms))
        .unwrap_or(DEFAULT_CLAMAV_COMMAND_TIMEOUT_MS)
}

fn env_definition_age_ms(value: Option<String>) -> i64 {
    value
        .and_then(|raw| raw.parse::<i64>().ok())
        .filter(|ms| *ms >= 60_000)
        .unwrap_or(DEFAULT_CLAMAV_MAX_DEFINITION_AGE_MS)
}

/// Real scanner-readiness port: ClamAV `PING`/`VERSION` over the configured
/// Unix socket plus a definition-age check, mirroring
/// `modules/files/server/src/adapters/clamav.rs` and the retained TS
/// `attachmentScannerReadiness`. Readiness is the only operation the
/// transfer application needs (scan execution stays with the scan-drain
/// owner). Any probe failure reports `false`, never an error, so intake
/// answers `ATTACHMENT_SCANNER_UNAVAILABLE` (503). Socket I/O is blocking
/// `std` UnixStream with the configured timeout; the commands are tiny.
pub struct ClamdBillingEvidenceScanner {
    config: ClamdBillingEvidenceConfig,
}

impl ClamdBillingEvidenceScanner {
    pub fn new(config: ClamdBillingEvidenceConfig) -> Self {
        Self { config }
    }

    /// Environment binding used by composition:
    /// `ERPX_CLAMD_SOCKET` and `ERPX_CLAMAV_DATABASE_DIR` (absolute paths,
    /// required), optional `ERPX_CLAMAV_MAX_DEFINITION_AGE_MS` and
    /// `ERPX_CLAMD_COMMAND_TIMEOUT_MS` with the retained TS fallbacks.
    pub fn from_env() -> Result<Self, BusinessError> {
        let socket = std::env::var("ERPX_CLAMD_SOCKET").map_err(|_| clamd_configuration())?;
        let database_directory =
            std::env::var("ERPX_CLAMAV_DATABASE_DIR").map_err(|_| clamd_configuration())?;
        Ok(Self::new(ClamdBillingEvidenceConfig::new(
            socket,
            database_directory,
            env_definition_age_ms(std::env::var("ERPX_CLAMAV_MAX_DEFINITION_AGE_MS").ok()),
            bounded_env_timeout_ms(std::env::var("ERPX_CLAMD_COMMAND_TIMEOUT_MS").ok()),
        )?))
    }

    /// Readiness facts for scan execution verdicts: `(engine, definition
    /// updated-at millis)` when PING/VERSION pass and definitions are
    /// current, else `None`. The scan-drain backend needs the engine and
    /// definition time the readiness-only `ready` port discards.
    pub fn readiness_facts(&self) -> Option<(String, i64)> {
        #[cfg(unix)]
        {
            let timeout = Duration::from_millis(self.config.command_timeout_ms);
            let pong = clamd_command(&self.config.socket, "PING", timeout)?;
            let version = clamd_command(&self.config.socket, "VERSION", timeout)?;
            if pong != "PONG" || !version.starts_with("ClamAV ") {
                return None;
            }
            let definition = newest_definition_millis(&self.config.database_directory)?;
            let age = now_millis().get().saturating_sub(definition);
            (age <= self.config.maximum_definition_age_ms).then_some((version, definition))
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    fn ready_now(&self) -> bool {
        #[cfg(unix)]
        {
            let timeout = Duration::from_millis(self.config.command_timeout_ms);
            let Some(pong) = clamd_command(&self.config.socket, "PING", timeout) else {
                return false;
            };
            let Some(version) = clamd_command(&self.config.socket, "VERSION", timeout) else {
                return false;
            };
            if pong != "PONG" || !version.starts_with("ClamAV ") {
                return false;
            }
            let Some(definition) = newest_definition_millis(&self.config.database_directory) else {
                return false;
            };
            let age = now_millis().get().saturating_sub(definition);
            age <= self.config.maximum_definition_age_ms
        }
        #[cfg(not(unix))]
        {
            false
        }
    }
}

impl BillingEvidenceScannerPort for ClamdBillingEvidenceScanner {
    fn ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
        Box::pin(async move { Ok(self.ready_now()) })
    }
}

pub struct ClamScanBillingEvidenceScanner<P = ClamScan> {
    inner: P,
}

impl<P: MalwareScanPort> ClamScanBillingEvidenceScanner<P> {
    pub fn new(inner: P) -> Self {
        Self { inner }
    }
}

impl ClamScanBillingEvidenceScanner<ClamScan> {
    pub fn from_env() -> Result<Self, BusinessError> {
        Ok(Self::new(
            ClamScan::from_env().map_err(malware_scan_failure)?,
        ))
    }
}

impl<P: MalwareScanPort> BillingEvidenceScannerPort for ClamScanBillingEvidenceScanner<P> {
    fn ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
        let now = now_millis().get();
        Box::pin(async move { Ok(self.inner.readiness(now).await.is_ok()) })
    }
}

#[cfg(unix)]
fn clamd_command(socket: &Path, command: &str, timeout: Duration) -> Option<String> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    stream.write_all(format!("z{command}\0").as_bytes()).ok()?;
    let mut response: Vec<u8> = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(count) => {
                if let Some(end) = chunk[..count].iter().position(|byte| *byte == 0) {
                    if response.len() + end > 4096 {
                        return None;
                    }
                    response.extend_from_slice(&chunk[..end]);
                    let text = std::str::from_utf8(&response).ok()?.trim();
                    if text.is_empty() {
                        return None;
                    }
                    return Some(text.to_owned());
                }
                if response.len() + count > 4096 {
                    return None;
                }
                response.extend_from_slice(&chunk[..count]);
            }
            Err(_) => return None,
        }
    }
}

#[cfg(unix)]
fn newest_definition_millis(directory: &Path) -> Option<i64> {
    let mut latest = 0i64;
    for name in ["daily.cvd", "daily.cld", "main.cvd", "main.cld"] {
        if let Ok(metadata) = std::fs::metadata(directory.join(name))
            && metadata.is_file()
            && let Ok(when) = metadata.modified().and_then(|time| {
                time.duration_since(UNIX_EPOCH)
                    .map_err(std::io::Error::other)
            })
            && let Ok(millis) = i64::try_from(when.as_millis())
        {
            latest = latest.max(millis);
        }
    }
    (latest != 0).then_some(latest)
}

fn padding_only(bytes: &[u8]) -> bool {
    // Retained TS `detectedAttachmentMediaType` padding set.
    bytes
        .iter()
        .all(|byte| matches!(byte, 0 | 9 | 10 | 12 | 13 | 32))
}

fn last_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|start| &haystack[*start..start + needle.len()] == needle)
}

/// Real content detection for the three admitted evidence types, mirroring
/// the retained TS `detectedAttachmentMediaType` branches exactly: a PDF
/// needs `%PDF-` plus a trailing `%%EOF` with only padding after it, a PNG
/// needs the PNG signature prefix and the exact IEND suffix, and a JPEG
/// needs the SOI prefix plus a final EOI marker with only padding after
/// it. A byte string matching a signature prefix but failing its tail
/// check detects as `None`, never as another type. The declared type does
/// not influence detection; the application compares the result to it.
pub fn detect_evidence_media_type(bytes: &[u8], _declared: &str) -> Option<String> {
    if bytes.len() >= 5 && bytes.starts_with(b"%PDF-") {
        let tail_start = bytes.len().saturating_sub(4096);
        let tail = &bytes[tail_start..];
        let eof = last_subslice(tail, b"%%EOF")?;
        return padding_only(&tail[eof + 5..]).then(|| "application/pdf".to_owned());
    }
    if bytes.len() >= 20 && bytes[0] == 0x89 && &bytes[1..4] == b"PNG" {
        // Retained TS suffix: the 12-byte IEND trailer.
        const TRAILER: [u8; 12] = [0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82];
        return (bytes[bytes.len() - TRAILER.len()..] == TRAILER).then(|| "image/png".to_owned());
    }
    if bytes.len() >= 5 && bytes[0] == 0xff && bytes[1] == 0xd8 && bytes[2] == 0xff {
        let mut end: Option<usize> = None;
        let mut index = bytes.len() - 2;
        while index >= 2 {
            if bytes[index] == 0xff && bytes[index + 1] == 0xd9 {
                end = Some(index + 2);
                break;
            }
            index -= 1;
        }
        return match end {
            Some(end) if padding_only(&bytes[end..]) => Some("image/jpeg".to_owned()),
            _ => None,
        };
    }
    None
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).ok().as_deref() == Some("true")
}

/// Retained TS gate: read-only rollback applies only while attachments v2
/// is disabled and the read-only switch is on.
fn read_only_gate(v2_enabled: bool, read_only_env: bool) -> bool {
    !v2_enabled && read_only_env
}

/// `EvidenceIntakePorts` assembled from the bound scanner port, the
/// read-only/freeze switches, and one content-detection function.
pub type EvidenceDetect = Arc<dyn Fn(&[u8], &str) -> Option<String> + Send + Sync>;

pub struct BillingEvidenceIntake {
    scanner: Arc<dyn BillingEvidenceScannerPort>,
    read_only: bool,
    uploads_frozen: bool,
    live_env: bool,
    detect: EvidenceDetect,
}

impl BillingEvidenceIntake {
    pub fn new(
        scanner: Arc<dyn BillingEvidenceScannerPort>,
        read_only: bool,
        uploads_frozen: bool,
        detect: EvidenceDetect,
    ) -> Self {
        Self {
            scanner,
            read_only,
            uploads_frozen,
            live_env: false,
            detect,
        }
    }

    /// Real environment intake: read-only/freeze gates are read live from
    /// `ERPX_ATTACHMENTS_V2` / `ERPX_ATTACHMENTS_READ_ONLY` /
    /// `ERPX_ATTACHMENT_UPLOAD_FREEZE` on every call (retained TS
    /// `attachmentUploadsFrozen` semantics) and detection is
    /// [`detect_evidence_media_type`].
    pub fn environment(scanner: Arc<dyn BillingEvidenceScannerPort>) -> Self {
        Self {
            scanner,
            read_only: false,
            uploads_frozen: false,
            live_env: true,
            detect: Arc::new(detect_evidence_media_type),
        }
    }

    /// Fail-closed intake: scanner never ready, detection never matches.
    pub fn fail_closed() -> Self {
        Self::new(
            Arc::new(FailClosedBillingEvidenceScannerPort),
            true,
            false,
            Arc::new(|_, _| None),
        )
    }
}

impl EvidenceIntakePorts for BillingEvidenceIntake {
    fn read_only(&self) -> bool {
        if self.live_env {
            read_only_gate(
                env_flag("ERPX_ATTACHMENTS_V2"),
                env_flag("ERPX_ATTACHMENTS_READ_ONLY"),
            )
        } else {
            self.read_only
        }
    }
    fn uploads_frozen(&self) -> bool {
        if self.live_env {
            env_flag("ERPX_ATTACHMENT_UPLOAD_FREEZE")
        } else {
            self.uploads_frozen
        }
    }
    fn scanner_ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
        self.scanner.ready()
    }
    fn detect(&self, bytes: &[u8], mime: &str) -> Option<String> {
        (self.detect)(bytes, mime)
    }
}

struct StoredObject {
    bytes: Vec<u8>,
    sha256: String,
}

/// In-memory byte store for tests and local wiring checks. `put_if_absent`
/// is create-only: a second put to an existing key returns `false` and the
/// application then compares `head_sha`, mirroring the retained
/// `etagDoesNotMatch: "*"` semantics. Bytes are copied in and out.
#[derive(Default)]
pub struct InMemoryEvidenceByteStore {
    objects: Mutex<HashMap<String, StoredObject>>,
}

impl InMemoryEvidenceByteStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stored object count, for test assertions only.
    pub fn len(&self) -> usize {
        self.objects.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl EvidenceByteStore for InMemoryEvidenceByteStore {
    fn get<'a>(&'a self, key: &'a str) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError> {
        let result = Ok(self
            .objects
            .lock()
            .unwrap()
            .get(key)
            .map(|object| object.bytes.clone()));
        Box::pin(async move { result })
    }

    fn head_sha<'a>(&'a self, key: &'a str) -> BillingFuture<'a, Option<String>, BusinessError> {
        let result = Ok(self
            .objects
            .lock()
            .unwrap()
            .get(key)
            .map(|object| object.sha256.clone()));
        Box::pin(async move { result })
    }

    fn put_if_absent<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        _mime: &'a str,
        sha: &'a str,
    ) -> BillingFuture<'a, bool, BusinessError> {
        let mut objects = self.objects.lock().unwrap();
        if objects.contains_key(key) {
            return Box::pin(async move { Ok(false) });
        }
        objects.insert(
            key.to_owned(),
            StoredObject {
                bytes: bytes.to_vec(),
                sha256: sha.to_owned(),
            },
        );
        Box::pin(async move { Ok(true) })
    }
}

/// SHA-256 (FIPS 180-4) hex digest, matching the PostgreSQL
/// `encode(sha256($bytes),'hex')` digest the repository binds. Implemented
/// owner-locally because this crate takes no new dependency edges.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut padded: Vec<u8> = Vec::with_capacity(bytes.len() + 72);
    padded.extend_from_slice(bytes);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for block in padded.chunks(64) {
        let mut w = [0u32; 64];
        for t in 0..16 {
            w[t] = u32::from_be_bytes([
                block[t * 4],
                block[t * 4 + 1],
                block[t * 4 + 2],
                block[t * 4 + 3],
            ]);
        }
        for t in 16..64 {
            let s0 = w[t - 15].rotate_right(7) ^ w[t - 15].rotate_right(18) ^ (w[t - 15] >> 3);
            let s1 = w[t - 2].rotate_right(17) ^ w[t - 2].rotate_right(19) ^ (w[t - 2] >> 10);
            w[t] = w[t - 16]
                .wrapping_add(s0)
                .wrapping_add(w[t - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) = (
            state[0], state[1], state[2], state[3], state[4], state[5], state[6], state[7],
        );
        for t in 0..64 {
            let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(sum1)
                .wrapping_add(choice)
                .wrapping_add(K[t])
                .wrapping_add(w[t]);
            let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = sum0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

/// Durable filesystem byte store rooted at one directory (the retained TS
/// local root is `{ERPX_DATA_DIR}/files/platform-billing`). Keys are
/// relative object keys such as `{holding}/quarantine/{evidence}/original`;
/// absolute keys, empty/dot/dot-dot components and backslashes are refused
/// so a stored key can never escape the root. `put_if_absent` is
/// create-only (`create_new`), mirroring `etagDoesNotMatch: "*"`;
/// `head_sha` is the SHA-256 hex of the stored bytes.
pub struct FilesystemEvidenceByteStore {
    root: PathBuf,
}

impl FilesystemEvidenceByteStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve(&self, key: &str) -> Result<PathBuf, BusinessError> {
        if key.is_empty() || key.starts_with('/') || key.contains('\\') || key.contains('\0') {
            return Err(evidence_store_unavailable());
        }
        let mut path = self.root.clone();
        for part in key.split('/') {
            if part.is_empty() || part == "." || part == ".." {
                return Err(evidence_store_unavailable());
            }
            path.push(part);
        }
        Ok(path)
    }
}

impl EvidenceByteStore for FilesystemEvidenceByteStore {
    fn get<'a>(&'a self, key: &'a str) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError> {
        let result = self.resolve(key).and_then(|path| {
            std::fs::read(&path).map(Some).or_else(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    Ok(None)
                } else {
                    Err(evidence_store_unavailable())
                }
            })
        });
        Box::pin(async move { result })
    }

    fn head_sha<'a>(&'a self, key: &'a str) -> BillingFuture<'a, Option<String>, BusinessError> {
        let result = self
            .resolve(key)
            .and_then(|path| match std::fs::read(&path) {
                Ok(bytes) => Ok(Some(sha256_hex(&bytes))),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(evidence_store_unavailable()),
            });
        Box::pin(async move { result })
    }

    fn put_if_absent<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        _mime: &'a str,
        _sha: &'a str,
    ) -> BillingFuture<'a, bool, BusinessError> {
        let result = (|| -> Result<bool, BusinessError> {
            let path = self.resolve(key)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|_| evidence_store_unavailable())?;
            }
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    file.write_all(bytes)
                        .and_then(|()| file.flush())
                        .map_err(|_| evidence_store_unavailable())?;
                    Ok(true)
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
                Err(_) => Err(evidence_store_unavailable()),
            }
        })();
        Box::pin(async move { result })
    }
}

static ACCESS_EVENT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn access_event_id(evidence_id: &str, now: TimestampMillis) -> String {
    let sequence = ACCESS_EVENT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!(
        "billing-evidence-access-{evidence_id}-{}-{sequence}",
        now.get()
    )
}

/// Owner-local backend bound to one registered Holding target. The HTTP
/// target supplies host/slug/origin; this struct supplies the Holding id
/// the slug was registered for plus every non-transport port.
pub struct BillingEvidenceTransferBackend {
    holding_id: HoldingId,
    session: Arc<dyn BillingEvidenceSessionPort>,
    unit_of_work: Option<PgUnitOfWork>,
    byte_store: Arc<dyn EvidenceByteStore>,
    intake: Arc<dyn EvidenceIntakePorts>,
    clock: Arc<dyn Fn() -> TimestampMillis + Send + Sync>,
}

impl BillingEvidenceTransferBackend {
    pub fn new(
        holding_id: HoldingId,
        pool: DatabasePool,
        session: Arc<dyn BillingEvidenceSessionPort>,
        byte_store: Arc<dyn EvidenceByteStore>,
        intake: Arc<dyn EvidenceIntakePorts>,
    ) -> Self {
        Self {
            holding_id,
            session,
            unit_of_work: Some(PgUnitOfWork::new(pool)),
            byte_store,
            intake,
            clock: Arc::new(now_millis),
        }
    }

    /// Fail-closed backend: no session, no unit of work, no byte store, no
    /// scanner. Every command answers 503 until composition binds the ports.
    pub fn fail_closed(holding_id: HoldingId) -> Self {
        Self {
            holding_id,
            session: Arc::new(FailClosedBillingEvidenceSessionPort),
            unit_of_work: None,
            byte_store: Arc::new(UnavailableEvidenceByteStore),
            intake: Arc::new(FailClosedEvidenceIntake),
            clock: Arc::new(now_millis),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> TimestampMillis + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    fn unit_of_work(&self) -> Result<&PgUnitOfWork, BusinessError> {
        self.unit_of_work.as_ref().ok_or_else(backend_unavailable)
    }
}

impl BillingEvidenceTransferHttpBackend for BillingEvidenceTransferBackend {
    fn upload<'a>(
        &'a self,
        request: BillingEvidenceUploadHttpRequest<'a>,
    ) -> BillingEvidenceTransferHttpFuture<'a, BillingEvidenceUploadHttpResponse> {
        Box::pin(async move {
            let actor = self
                .session
                .actor(request.headers, &self.holding_id)
                .await?;
            let unit = self.unit_of_work()?.clone();
            let holding = self.holding_id.clone();
            let store = self.byte_store.clone();
            let intake = self.intake.clone();
            let command = request.command;
            let now = (self.clock)();
            let actor_for_unit = actor.clone();
            let store_after = store.clone();
            let intake_after = intake.clone();
            let holding_after = holding.clone();
            let actor_after = actor_for_unit.clone();
            let command_after = command.clone();
            let prepared = unit
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let intake = intake.clone();
                    let holding = holding.clone();
                    let actor = actor_for_unit.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        let mut repository = PgBillingEvidenceTransfer::new(connection);
                        prepare_upload(
                            &mut repository,
                            intake.as_ref(),
                            &actor,
                            &holding,
                            &command,
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(persistence)?;
            let outcome = match prepared {
                UploadPreparation::Replay(outcome) => outcome,
                UploadPreparation::Ready(prepared) => {
                    store_upload(
                        store_after.as_ref(),
                        intake_after.as_ref(),
                        &prepared,
                        &command_after,
                    )
                    .await?;
                    let holding = holding_after.clone();
                    let actor = actor_after.clone();
                    let command = command_after.clone();
                    unit.run_once::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            let holding = holding.clone();
                            let actor = actor.clone();
                            let command = command.clone();
                            let prepared = prepared.clone();
                            Box::pin(async move {
                                let mut repository =
                                    PgBillingEvidenceTransfer::new(connection);
                                retain_upload(
                                    &mut repository,
                                    &actor,
                                    &holding,
                                    &prepared,
                                    &command,
                                    now,
                                )
                                .await
                            })
                        },
                    )
                    .await
                    .map_err(persistence)?
                }
            };
            let context = serde_json::to_value(actor.context(&self.holding_id))
                .map_err(|_| backend_unavailable())?;
            Ok(BillingEvidenceUploadHttpResponse {
                id: outcome.id().to_owned(),
                state: outcome.state().to_owned(),
                http_status: outcome.http_status(),
                context,
            })
        })
    }

    fn download<'a>(
        &'a self,
        request: BillingEvidenceDownloadHttpRequest<'a>,
    ) -> BillingEvidenceTransferHttpFuture<'a, BillingEvidenceDownloadHttpResponse> {
        Box::pin(async move {
            let actor = self
                .session
                .actor(request.headers, &self.holding_id)
                .await?;
            let unit = self.unit_of_work()?.clone();
            let holding = self.holding_id.clone();
            let store = self.byte_store.clone();
            let command = request.command;
            let now = (self.clock)();
            let event_id = access_event_id(&command.evidence_id, now);
            let store_after = store.clone();
            let holding_after = holding.clone();
            let actor_after = actor.clone();
            let event_id_after = event_id.clone();
            let prepared = unit
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let holding = holding.clone();
                    let actor = actor.clone();
                    let command = command.clone();
                    let event_id = event_id.clone();
                    Box::pin(async move {
                        let mut repository = PgBillingEvidenceTransfer::new(connection);
                        prepare_download(
                            &mut repository,
                            &actor,
                            &holding,
                            &command,
                            &event_id,
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(persistence)?;
            let downloaded = match prepared {
                DownloadPreparation::Denied(outcome) => outcome,
                DownloadPreparation::Ready(row) => {
                    let bytes = fetch_download(store_after.as_ref(), &row).await?;
                    let holding = holding_after.clone();
                    let actor = actor_after.clone();
                    let event_id = event_id_after.clone();
                    unit.run_once::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            let holding = holding.clone();
                            let actor = actor.clone();
                            let event_id = event_id.clone();
                            Box::pin(async move {
                                let mut repository =
                                    PgBillingEvidenceTransfer::new(connection);
                                finish_download(
                                    &mut repository,
                                    &actor,
                                    &holding,
                                    &row,
                                    bytes,
                                    &event_id,
                                    now,
                                )
                                .await
                            })
                        },
                    )
                    .await
                    .map_err(persistence)?
                }
            };
            download_response(downloaded)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::evidence_transfer_http::BillingEvidenceTransferHttpState;
    use crate::domain::evidence_transfer::{DownloadEvidence, UploadEvidence};
    use erpx_platform_runtime_server::public::http_support::StatusCode;
    use erpx_platform_shared_server::public::{AssignmentId, CommandKey, UserId};

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn holding() -> HoldingId {
        HoldingId::new("h001").unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        headers
    }

    fn upload_request<'a>(headers: &'a HeaderMap) -> BillingEvidenceUploadHttpRequest<'a> {
        BillingEvidenceUploadHttpRequest {
            host: "holding.erpxbrowser.test:3102",
            holding_slug: "acme",
            command: UploadEvidence {
                key: CommandKey::new("billing:evidence:1").unwrap(),
                mime: "application/pdf".into(),
                filename: "a.pdf".into(),
                bytes: vec![1, 2, 3],
            },
            headers,
        }
    }

    fn download_request<'a>(headers: &'a HeaderMap) -> BillingEvidenceDownloadHttpRequest<'a> {
        BillingEvidenceDownloadHttpRequest {
            host: "holding.erpxbrowser.test:3102",
            holding_slug: "acme",
            command: DownloadEvidence {
                evidence_id: "ev-1".into(),
            },
            headers,
        }
    }

    struct FixedSession;

    impl BillingEvidenceSessionPort for FixedSession {
        fn actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _target: &'a HoldingId,
        ) -> BillingEvidenceTransferHttpFuture<'a, BillingActor> {
            Box::pin(async move {
                Ok(BillingActor {
                    user_id: UserId::new("u-admin").unwrap(),
                    assignment_id: AssignmentId::new("a-1").unwrap(),
                    holding_id: Some(holding()),
                    platform: true,
                    role: "platform_admin".into(),
                    expires_at: None,
                })
            })
        }
    }

    #[test]
    fn fail_closed_backend_denies_upload_and_download_with_503() {
        let backend = BillingEvidenceTransferBackend::fail_closed(holding());
        let headers = headers();
        let upload = block_on(backend.upload(upload_request(&headers))).unwrap_err();
        assert_eq!(upload.code, "BILLING_EVIDENCE_SESSION_UNAVAILABLE");
        assert_eq!(upload.kind, FailureKind::Unavailable);
        let download = block_on(backend.download(download_request(&headers))).unwrap_err();
        assert_eq!(download.code, "BILLING_EVIDENCE_SESSION_UNAVAILABLE");
        assert_eq!(download.kind, FailureKind::Unavailable);
    }

    #[test]
    fn resolved_session_without_unit_of_work_still_fails_closed() {
        let mut backend = BillingEvidenceTransferBackend::fail_closed(holding());
        backend.session = Arc::new(FixedSession);
        let headers = headers();
        let upload = block_on(backend.upload(upload_request(&headers))).unwrap_err();
        assert_eq!(upload.code, "BILLING_EVIDENCE_BACKEND_UNAVAILABLE");
        assert_eq!(upload.kind, FailureKind::Unavailable);
        let download = block_on(backend.download(download_request(&headers))).unwrap_err();
        assert_eq!(download.code, "BILLING_EVIDENCE_BACKEND_UNAVAILABLE");
    }

    #[test]
    fn fail_closed_backend_answers_503_through_http_state() {
        use crate::adapters::evidence_transfer_http::BillingEvidenceTransferHttpTarget;
        let state =
            BillingEvidenceTransferHttpState::new(vec![BillingEvidenceTransferHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: Arc::new(BillingEvidenceTransferBackend::fail_closed(holding())),
            }])
            .unwrap();
        let mut h = headers();
        h.insert("origin", "http://127.0.0.1:3102".parse().unwrap());
        h.insert("idempotency-key", "billing:evidence:1".parse().unwrap());
        h.insert("content-type", "application/pdf".parse().unwrap());
        let upload = block_on(state.upload(&h, "acme", None, &[1, 2, 3]));
        assert_eq!(upload.status(), StatusCode::SERVICE_UNAVAILABLE);
        let download = block_on(state.download(&h, "acme", "ev-1", None));
        assert_eq!(download.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn in_memory_byte_store_is_create_only_and_round_trips() {
        let store = InMemoryEvidenceByteStore::new();
        assert!(store.is_empty());
        assert!(block_on(store.put_if_absent("k", &[9, 8], "application/pdf", "sha9")).unwrap());
        assert!(!block_on(store.put_if_absent("k", &[1], "application/pdf", "sha1")).unwrap());
        assert_eq!(block_on(store.get("k")).unwrap(), Some(vec![9, 8]));
        assert_eq!(
            block_on(store.head_sha("k")).unwrap().as_deref(),
            Some("sha9")
        );
        assert_eq!(block_on(store.get("missing")).unwrap(), None);
        assert_eq!(block_on(store.head_sha("missing")).unwrap(), None);
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn fail_closed_scanner_and_intake_never_ready() {
        let scanner = FailClosedBillingEvidenceScannerPort;
        assert!(!block_on(scanner.ready()).unwrap());
        let intake = BillingEvidenceIntake::fail_closed();
        assert!(intake.read_only());
        assert!(!intake.uploads_frozen());
        assert!(!block_on(intake.scanner_ready()).unwrap());
        assert_eq!(intake.detect(&[1, 2, 3], "application/pdf"), None);
    }

    #[test]
    fn intake_delegates_to_bound_scanner_and_detect() {
        struct ReadyScanner;
        impl BillingEvidenceScannerPort for ReadyScanner {
            fn ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
                Box::pin(async move { Ok(true) })
            }
        }
        let intake = BillingEvidenceIntake::new(
            Arc::new(ReadyScanner),
            false,
            true,
            Arc::new(|bytes: &[u8], mime: &str| (bytes == [1, 2, 3]).then(|| mime.to_owned())),
        );
        assert!(!intake.read_only());
        assert!(intake.uploads_frozen());
        assert!(block_on(intake.scanner_ready()).unwrap());
        assert_eq!(
            intake.detect(&[1, 2, 3], "application/pdf"),
            Some("application/pdf".into())
        );
        assert_eq!(intake.detect(&[9], "application/pdf"), None);
    }

    #[test]
    fn fail_closed_session_port_is_unavailable_kind() {
        let port = FailClosedBillingEvidenceSessionPort;
        let target = holding();
        let err = block_on(port.actor(&headers(), &target)).unwrap_err();
        assert_eq!(err.kind, FailureKind::Unavailable);
        assert_eq!(err.code, "BILLING_EVIDENCE_SESSION_UNAVAILABLE");
    }

    fn session_headers() -> HeaderMap {
        let mut headers = headers();
        headers.insert("x-erpx-context-user", "u-admin".parse().unwrap());
        headers.insert("x-erpx-context-assignment", "a-1".parse().unwrap());
        headers.insert("x-erpx-platform-role", "platform_admin".parse().unwrap());
        headers
    }

    #[test]
    fn header_session_port_resolves_gateway_facts() {
        let port = HeaderBillingEvidenceSessionPort;
        let actor = block_on(port.actor(&session_headers(), &holding())).unwrap();
        assert_eq!(actor.user_id.as_str(), "u-admin");
        assert_eq!(actor.assignment_id.as_str(), "a-1");
        assert_eq!(actor.role, "platform_admin");
        assert!(actor.platform);
        assert_eq!(actor.holding_id, Some(holding()));
        assert_eq!(actor.expires_at, None);

        let mut expiring = session_headers();
        expiring.insert("x-erpx-context-expires-at", "12345".parse().unwrap());
        let actor = block_on(port.actor(&expiring, &holding())).unwrap();
        assert_eq!(actor.expires_at, Some(12345));
    }

    #[test]
    fn header_session_port_requires_mapped_session_facts() {
        let port = HeaderBillingEvidenceSessionPort;
        let target = holding();
        // No gateway mapping at all.
        let err = block_on(port.actor(&headers(), &target)).unwrap_err();
        assert_eq!(err.kind, FailureKind::Unauthenticated);
        assert_eq!(err.code, "SIGN_IN_REQUIRED");
        // Duplicate user header is invalid, never first-value-wins.
        let mut duplicate = session_headers();
        duplicate.append("x-erpx-context-user", "u-other".parse().unwrap());
        let err = block_on(port.actor(&duplicate, &target)).unwrap_err();
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert_eq!(err.code, "BILLING_REQUEST_INVALID");
        // Malformed expiry is invalid.
        let mut bad_expiry = session_headers();
        bad_expiry.insert("x-erpx-context-expires-at", "soon".parse().unwrap());
        let err = block_on(port.actor(&bad_expiry, &target)).unwrap_err();
        assert_eq!(err.code, "BILLING_REQUEST_INVALID");
    }

    #[test]
    fn sha256_hex_matches_postgres_sha256_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn detect_evidence_media_type_mirrors_retained_signatures() {
        let mut pdf = b"%PDF-1.7 body".to_vec();
        pdf.extend_from_slice(b"%%EOF");
        assert_eq!(
            detect_evidence_media_type(&pdf, "application/pdf").as_deref(),
            Some("application/pdf")
        );
        let mut pdf_padded = pdf.clone();
        pdf_padded.extend_from_slice(b" \n");
        assert_eq!(
            detect_evidence_media_type(&pdf_padded, "application/pdf").as_deref(),
            Some("application/pdf")
        );
        // EOF followed by junk does not detect.
        let mut pdf_junk = pdf.clone();
        pdf_junk.extend_from_slice(b"x");
        assert_eq!(
            detect_evidence_media_type(&pdf_junk, "application/pdf"),
            None
        );
        // Declared type never changes the detected type.
        assert_eq!(
            detect_evidence_media_type(&pdf, "image/png").as_deref(),
            Some("application/pdf")
        );

        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(&[0u8; 8]);
        png.extend_from_slice(&[0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]);
        assert_eq!(
            detect_evidence_media_type(&png, "image/png").as_deref(),
            Some("image/png")
        );
        let mut png_bad = png.clone();
        *png_bad.last_mut().unwrap() = 0;
        assert_eq!(detect_evidence_media_type(&png_bad, "image/png"), None);

        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
        jpeg.extend_from_slice(&[1, 2, 3]);
        jpeg.extend_from_slice(&[0xff, 0xd9]);
        assert_eq!(
            detect_evidence_media_type(&jpeg, "image/jpeg").as_deref(),
            Some("image/jpeg")
        );
        let mut jpeg_bad = jpeg.clone();
        jpeg_bad.extend_from_slice(b"x");
        assert_eq!(detect_evidence_media_type(&jpeg_bad, "image/jpeg"), None);

        assert_eq!(
            detect_evidence_media_type(&[1, 2, 3], "application/pdf"),
            None
        );
        assert_eq!(detect_evidence_media_type(b"", "application/pdf"), None);
    }

    #[test]
    fn environment_intake_uses_real_detection_and_live_gates() {
        struct ReadyScanner;
        impl BillingEvidenceScannerPort for ReadyScanner {
            fn ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
                Box::pin(async move { Ok(true) })
            }
        }
        let intake = BillingEvidenceIntake::environment(Arc::new(ReadyScanner));
        let mut pdf = b"%PDF-1.7 body".to_vec();
        pdf.extend_from_slice(b"%%EOF");
        assert_eq!(
            intake.detect(&pdf, "application/pdf").as_deref(),
            Some("application/pdf")
        );
        assert_eq!(intake.detect(&[1, 2, 3], "application/pdf"), None);
        // Gate truth table mirrors retained TS `attachmentsV2ReadOnly`.
        assert!(read_only_gate(false, true));
        assert!(!read_only_gate(true, true));
        assert!(!read_only_gate(false, false));
        assert!(!read_only_gate(true, false));
    }

    #[test]
    fn clamd_config_validation_and_unreachable_socket_is_not_ready() {
        assert!(ClamdBillingEvidenceConfig::new("relative.sock", "/db", 60_000, 5_000).is_err());
        assert!(ClamdBillingEvidenceConfig::new("/sock", "/db", 59_999, 5_000).is_err());
        assert!(ClamdBillingEvidenceConfig::new("/sock", "/db", 60_000, 24).is_err());
        assert!(ClamdBillingEvidenceConfig::new("/sock", "/db", 60_000, 5_001).is_err());
        let scanner = ClamdBillingEvidenceScanner::new(
            ClamdBillingEvidenceConfig::new(
                "/nonexistent-erpx-clamd.sock",
                "/nonexistent-erpx-clamav-db",
                60_000,
                250,
            )
            .unwrap(),
        );
        assert!(!block_on(scanner.ready()).unwrap());
    }

    #[test]
    fn filesystem_byte_store_is_create_only_and_contained() {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "erpx-billing-evidence-test-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let store = FilesystemEvidenceByteStore::new(&root);
        let key = "h001/quarantine/ev-1/original";
        assert!(block_on(store.put_if_absent(key, &[9, 8, 7], "application/pdf", "x")).unwrap());
        assert!(!block_on(store.put_if_absent(key, &[1], "application/pdf", "y")).unwrap());
        assert_eq!(block_on(store.get(key)).unwrap(), Some(vec![9, 8, 7]));
        assert_eq!(
            block_on(store.head_sha(key)).unwrap().as_deref(),
            Some(sha256_hex(&[9, 8, 7]).as_str())
        );
        assert_eq!(block_on(store.get("h001/missing")).unwrap(), None);
        assert_eq!(block_on(store.head_sha("h001/missing")).unwrap(), None);
        // Traversal, absolute and backslash keys never reach the filesystem.
        for bad in [
            "../evil",
            "h001/../evil",
            "/abs",
            "h001\\evil",
            "",
            "h001//x",
        ] {
            let err = block_on(store.get(bad)).unwrap_err();
            assert_eq!(
                err.code, "BILLING_EVIDENCE_STORE_UNAVAILABLE",
                "key {bad:?}"
            );
            assert!(block_on(store.put_if_absent(bad, &[1], "application/pdf", "z")).is_err());
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn download_response_maps_allowed_and_rejects_denied_without_bytes() {
        use crate::application::evidence_transfer::DownloadedEvidence;
        use crate::domain::evidence_transfer::evidence_not_available;
        let allowed = download_response(DownloadOutcome::Allowed(DownloadedEvidence {
            bytes: vec![9],
            mime: "application/pdf".into(),
            filename: "a.pdf".into(),
        }))
        .unwrap();
        assert_eq!(allowed.bytes, vec![9]);
        assert_eq!(allowed.mime, "application/pdf");
        assert_eq!(allowed.filename, "a.pdf");
        let denied = download_response(DownloadOutcome::Denied(evidence_not_available()))
            .unwrap_err();
        assert_eq!(denied, evidence_not_available());
    }
}
