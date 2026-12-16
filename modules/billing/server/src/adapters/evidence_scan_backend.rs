//! Owner-local backend for `billing_evidence_scan_router`.
//!
//! The HTTP ingress owns transport facts only; this adapter owns the
//! composition binding: session resolution (reusing the evidence-transfer
//! header session port), the pool-backed scan repository, the object byte
//! store, content detection, frozen-upload gate and scanner execution.
//!
//! Binding map for the lead (one line per registered Holding target):
//! - `session`: [`HeaderBillingEvidenceSessionPort`] (same private-gateway
//!   headers as evidence transfer); the drain additionally requires
//!   `platform_admin` via `require_evidence_upload`.
//! - `pool`: `DatabasePool` for the Control database; claim/mark are
//!   single statements, complete/retry are short per-attempt transactions.
//! - `byte_store`: the same bound evidence store as transfer
//!   (`FilesystemEvidenceByteStore` in production, `InMemoryEvidenceByteStore`
//!   in tests).
//! - `scanner`: [`ClamdBillingEvidenceScannerPort`] (`zINSTREAM` over
//!   `ClamdBillingEvidenceConfig`, readiness facts from the transfer
//!   scanner) behind [`BoundEvidenceDrainPorts`].
//!
//! `BillingEvidenceScanBackend::new(holding, pool, Arc::new(HeaderBillingEvidenceSessionPort),
//! Arc::new(FilesystemEvidenceByteStore::new(root)),
//! Arc::new(ClamdBillingEvidenceScanPort::from_env()?),
//! Arc::new(BillingEvidenceIntake::environment(Arc::new(ClamdBillingEvidenceScanner::from_env()?))))`
//! with `BillingEvidenceIntake` from the transfer backend.
//! is the real binding. [`BillingEvidenceScanBackend::fail_closed`] remains
//! the unbound placeholder: it resolves no session and opens no work.
use crate::adapters::evidence_scan_http::{
    BillingEvidenceScanHttpBackend, BillingEvidenceScanHttpFuture, BillingEvidenceScanHttpRequest,
    BillingEvidenceScanHttpResponse,
};
use crate::adapters::evidence_scan_postgres::PgBillingEvidenceScan;
use crate::adapters::evidence_transfer_backend::{
    BillingEvidenceSessionPort, ClamdBillingEvidenceConfig, ClamdBillingEvidenceScanner,
    FailClosedBillingEvidenceSessionPort, detect_evidence_media_type, sha256_hex,
};
use crate::application::BillingFuture;
use crate::application::evidence_scan::{
    EvidenceDrainPorts, EvidenceScanPort, FailClosedEvidenceScanPort,
    drain_billing_evidence_scans,
};
use crate::application::evidence_transfer::{
    EvidenceByteStore, EvidenceIntakePorts, FailClosedEvidenceIntake, UnavailableEvidenceByteStore,
};
use crate::domain::evidence_scan::ScanVerdict;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId, TimestampMillis};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_EVIDENCE_SCAN_BACKEND_UNAVAILABLE",
        "The native Billing evidence scan backend is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => backend_unavailable(),
    }
}

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    TimestampMillis::new(millis)
}

fn clamd_failure(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The private malware scanner is unavailable.",
    )
}

/// Real scanner-execution port: readiness probes plus one `zINSTREAM`
/// scan over the configured Unix socket, mirroring the files crate
/// `ClamAvScanner::scan` verdict parsing. Socket I/O is blocking `std`
/// with the configured command timeout; payloads are the bounded
/// quarantined originals (<= 10 MiB).
pub struct ClamdBillingEvidenceScanPort {
    config: ClamdBillingEvidenceConfig,
    readiness: ClamdBillingEvidenceScanner,
}

impl ClamdBillingEvidenceScanPort {
    pub fn new(config: ClamdBillingEvidenceConfig) -> Self {
        Self {
            readiness: ClamdBillingEvidenceScanner::new(config.clone()),
            config,
        }
    }

    /// Environment binding used by composition (same variables as the
    /// transfer readiness scanner).
    pub fn from_env() -> Result<Self, BusinessError> {
        Ok(Self::new(ClamdBillingEvidenceConfig::from_env()?))
    }

    fn scan_now(&self, bytes: &[u8]) -> Result<ScanVerdict, BusinessError> {
        let Some((engine, definition_updated_at)) = self.readiness.readiness_facts() else {
            return Err(clamd_failure("CLAMD_UNHEALTHY"));
        };
        #[cfg(unix)]
        {
            let timeout = Duration::from_millis(self.config.command_timeout_ms);
            let response = instream_scan(&self.config.socket, bytes, timeout)?;
            if response == "stream: OK" {
                return Ok(ScanVerdict {
                    clean: true,
                    engine,
                    signature: None,
                    definition_updated_at,
                });
            }
            if let Some(signature) = response
                .strip_prefix("stream: ")
                .and_then(|text| text.strip_suffix(" FOUND"))
            {
                if signature.is_empty() || signature.contains(['\r', '\n']) {
                    return Err(clamd_failure("CLAMD_SCAN_RESPONSE"));
                }
                return Ok(ScanVerdict {
                    clean: false,
                    engine,
                    signature: Some(signature.to_owned()),
                    definition_updated_at,
                });
            }
            Err(clamd_failure("CLAMD_SCAN_RESPONSE"))
        }
        #[cfg(not(unix))]
        {
            let _ = bytes;
            Err(clamd_failure("CLAMD_UNAVAILABLE"))
        }
    }
}

#[cfg(unix)]
fn instream_scan(socket: &Path, bytes: &[u8], timeout: Duration) -> Result<String, BusinessError> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(socket).map_err(|_| clamd_failure("CLAMD_UNAVAILABLE"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|_| clamd_failure("CLAMD_UNAVAILABLE"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|_| clamd_failure("CLAMD_UNAVAILABLE"))?;
    stream
        .write_all(b"zINSTREAM\0")
        .map_err(|_| clamd_failure("CLAMD_UNAVAILABLE"))?;
    for chunk in bytes.chunks(64 * 1024) {
        stream
            .write_all(&(chunk.len() as u32).to_be_bytes())
            .map_err(|_| clamd_failure("CLAMD_UNAVAILABLE"))?;
        stream
            .write_all(chunk)
            .map_err(|_| clamd_failure("CLAMD_UNAVAILABLE"))?;
    }
    stream
        .write_all(&[0; 4])
        .map_err(|_| clamd_failure("CLAMD_UNAVAILABLE"))?;
    let mut response: Vec<u8> = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return Err(clamd_failure("CLAMD_TRUNCATED_RESPONSE")),
            Ok(count) => {
                if let Some(end) = chunk[..count].iter().position(|byte| *byte == 0) {
                    if response.len() + end > 4096 {
                        return Err(clamd_failure("CLAMD_RESPONSE_LIMIT"));
                    }
                    response.extend_from_slice(&chunk[..end]);
                    let text = std::str::from_utf8(&response)
                        .map_err(|_| clamd_failure("CLAMD_SCAN_RESPONSE"))?
                        .trim();
                    if text.is_empty() {
                        return Err(clamd_failure("CLAMD_EMPTY_RESPONSE"));
                    }
                    return Ok(text.to_owned());
                }
                if response.len() + count > 4096 {
                    return Err(clamd_failure("CLAMD_RESPONSE_LIMIT"));
                }
                response.extend_from_slice(&chunk[..count]);
            }
            Err(_) => return Err(clamd_failure("CLAMD_UNAVAILABLE")),
        }
    }
}

impl EvidenceScanPort for ClamdBillingEvidenceScanPort {
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BillingFuture<'a, ScanVerdict, BusinessError> {
        let result = self.scan_now(bytes);
        Box::pin(async move { result })
    }
}

/// Drain ports assembled from the bound byte store, scanner execution,
/// intake gates (frozen uploads), real content detection and sha256.
pub struct BoundEvidenceDrainPorts {
    byte_store: Arc<dyn EvidenceByteStore>,
    scanner: Arc<dyn EvidenceScanPort>,
    intake: Arc<dyn EvidenceIntakePorts>,
    clock: Arc<dyn Fn() -> TimestampMillis + Send + Sync>,
    sequence: AtomicU64,
}

impl BoundEvidenceDrainPorts {
    pub fn new(
        byte_store: Arc<dyn EvidenceByteStore>,
        scanner: Arc<dyn EvidenceScanPort>,
        intake: Arc<dyn EvidenceIntakePorts>,
    ) -> Self {
        Self {
            byte_store,
            scanner,
            intake,
            clock: Arc::new(now_millis),
            sequence: AtomicU64::new(0),
        }
    }

    pub fn with_clock(
        mut self,
        clock: Arc<dyn Fn() -> TimestampMillis + Send + Sync>,
    ) -> Self {
        self.clock = clock;
        self
    }
}

impl EvidenceDrainPorts for BoundEvidenceDrainPorts {
    fn uploads_frozen(&self) -> bool {
        self.intake.uploads_frozen()
    }
    fn object_bytes<'a>(
        &'a self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError> {
        self.byte_store.get(key)
    }
    fn hash(&self, bytes: &[u8]) -> String {
        sha256_hex(bytes)
    }
    fn detect(&self, bytes: &[u8], mime: &str) -> Option<String> {
        detect_evidence_media_type(bytes, mime)
    }
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BillingFuture<'a, ScanVerdict, BusinessError> {
        self.scanner.scan(bytes)
    }
    fn now(&self) -> TimestampMillis {
        (self.clock)()
    }
    fn next_id(&self) -> String {
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        format!("{}-{sequence}", self.now().get())
    }
}

/// Owner-local backend bound to one registered Holding target.
pub struct BillingEvidenceScanBackend {
    holding_id: HoldingId,
    session: Arc<dyn BillingEvidenceSessionPort>,
    repository: Option<PgBillingEvidenceScan>,
    ports: Arc<dyn EvidenceDrainPorts>,
}

impl BillingEvidenceScanBackend {
    pub fn new(
        holding_id: HoldingId,
        pool: DatabasePool,
        session: Arc<dyn BillingEvidenceSessionPort>,
        byte_store: Arc<dyn EvidenceByteStore>,
        scanner: Arc<dyn EvidenceScanPort>,
        intake: Arc<dyn EvidenceIntakePorts>,
    ) -> Self {
        Self {
            holding_id,
            session,
            repository: Some(PgBillingEvidenceScan::new(pool)),
            ports: Arc::new(BoundEvidenceDrainPorts::new(byte_store, scanner, intake)),
        }
    }

    /// Fail-closed backend: no session, no repository. Every drain
    /// answers 503 until composition binds the ports.
    pub fn fail_closed(holding_id: HoldingId) -> Self {
        Self {
            holding_id,
            session: Arc::new(FailClosedBillingEvidenceSessionPort),
            repository: None,
            ports: Arc::new(BoundEvidenceDrainPorts::new(
                Arc::new(UnavailableEvidenceByteStore),
                Arc::new(FailClosedEvidenceScanPort),
                Arc::new(FailClosedEvidenceIntake),
            )),
        }
    }

    pub fn with_ports(mut self, ports: Arc<dyn EvidenceDrainPorts>) -> Self {
        self.ports = ports;
        self
    }
}

impl BillingEvidenceScanHttpBackend for BillingEvidenceScanBackend {
    fn drain<'a>(
        &'a self,
        request: BillingEvidenceScanHttpRequest<'a>,
    ) -> BillingEvidenceScanHttpFuture<'a, BillingEvidenceScanHttpResponse> {
        Box::pin(async move {
            let actor = self
                .session
                .actor(request.headers, &self.holding_id)
                .await?;
            actor.require_evidence_upload(&self.holding_id, self.ports.now())?;
            let mut repository = self
                .repository
                .clone()
                .ok_or_else(backend_unavailable)?;
            let processed = drain_billing_evidence_scans(
                &mut repository,
                self.ports.as_ref(),
                &request.command,
            )
            .await
            .map_err(persistence)?;
            let context = serde_json::to_value(actor.context(&self.holding_id))
                .map_err(|_| backend_unavailable())?;
            Ok(BillingEvidenceScanHttpResponse { processed, context })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::evidence_transfer_backend::BillingEvidenceIntake;
    use erpx_platform_shared_server::public::HoldingId;

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn holding() -> HoldingId {
        HoldingId::new("h001").unwrap()
    }

    #[test]
    fn fail_closed_backend_denies_session_before_any_work() {
        let backend = BillingEvidenceScanBackend::fail_closed(holding());
        let headers = HeaderMap::new();
        let request = BillingEvidenceScanHttpRequest {
            host: "holding.erpxbrowser.test:3102",
            holding_slug: "acme",
            command: crate::domain::evidence_scan::DrainEvidenceScans::default(),
            headers: &headers,
        };
        let err = block_on(backend.drain(request)).unwrap_err();
        assert_eq!(err.code, "BILLING_EVIDENCE_SESSION_UNAVAILABLE");
    }

    #[test]
    fn clamav_scan_port_fails_closed_without_daemon() {
        let port = ClamdBillingEvidenceScanPort::new(
            ClamdBillingEvidenceConfig::new(
                "/nonexistent-erpx-clamd.sock",
                "/nonexistent-erpx-clamav-db",
                60_000,
                250,
            )
            .unwrap(),
        );
        let err = block_on(port.scan(b"%PDF-1.7 body")).unwrap_err();
        assert_eq!(err.code, "CLAMD_UNHEALTHY");
    }

    #[test]
    fn bound_ports_hash_is_sha256_hex_and_detects_pdf() {
        struct ReadyScanner;
        impl EvidenceScanPort for ReadyScanner {
            fn scan<'a>(
                &'a self,
                _bytes: &'a [u8],
            ) -> BillingFuture<'a, ScanVerdict, BusinessError> {
                Box::pin(async {
                    Ok(ScanVerdict {
                        clean: true,
                        engine: "ClamAV test".into(),
                        signature: None,
                        definition_updated_at: 1,
                    })
                })
            }
        }
        let ports = BoundEvidenceDrainPorts::new(
            Arc::new(crate::adapters::evidence_transfer_backend::InMemoryEvidenceByteStore::new()),
            Arc::new(ReadyScanner),
            Arc::new(BillingEvidenceIntake::environment(Arc::new(
                crate::adapters::evidence_transfer_backend::FailClosedBillingEvidenceScannerPort,
            ))),
        );
        assert_eq!(
            ports.hash(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut pdf = b"%PDF-1.7 body".to_vec();
        pdf.extend_from_slice(b"%%EOF");
        assert_eq!(
            ports.detect(&pdf, "application/pdf").as_deref(),
            Some("application/pdf")
        );
        assert!(!ports.uploads_frozen());
    }
}
