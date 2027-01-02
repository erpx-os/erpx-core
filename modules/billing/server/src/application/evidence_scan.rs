//! Native Billing evidence scan-drain use case.
//!
//! Mirrors the retained TypeScript `drainBillingEvidenceScans` exactly:
//! offline-migration drains require frozen uploads; each iteration claims
//! one due attempt under a fresh lease, marks its evidence scanning, then
//! verifies the stored bytes (presence, 1 byte..10 MiB, sha256, detected
//! media type) before one scanner execution. Clean/infected verdicts
//! complete the lease; any step failure schedules the bounded retry
//! (attempt < 6, exponential backoff) or seals the attempt as errored.
//! A missing source aborts the drain, as in TS. Repository completion
//! failures propagate instead of falling into the retry path: the TS
//! catch-all would immediately re-enter the same failing transaction.
use super::BillingFuture;
use crate::domain::evidence_scan::{
    DrainEvidenceScans, ScanJob, ScanVerdict, evidence_source_missing, offline_scan_requires_freeze,
    scan_backoff_ms, scan_retry_allowed, scan_retry_code,
};
use crate::domain::evidence_transfer::{EvidenceSource, MAX_EVIDENCE_BYTES, scanner_unavailable};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};

pub trait BillingEvidenceScanRepository: Send {
    type Error: From<BusinessError> + Send;

    fn claim_scan<'a>(
        &'a mut self,
        now: TimestampMillis,
        lease: &'a str,
    ) -> BillingFuture<'a, Option<ScanJob>, Self::Error>;
    fn scan_source<'a>(
        &'a mut self,
        evidence_id: &'a str,
    ) -> BillingFuture<'a, Option<EvidenceSource>, Self::Error>;
    fn mark_scanning<'a>(&'a mut self, evidence_id: &'a str) -> BillingFuture<'a, (), Self::Error>;
    fn complete_scan<'a>(
        &'a mut self,
        facts: &'a CompleteScan<'a>,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn retry_scan<'a>(&'a mut self, facts: &'a RetryScan<'a>) -> BillingFuture<'a, (), Self::Error>;
}

#[derive(Clone, Debug)]
pub struct CompleteScan<'a> {
    pub job: &'a ScanJob,
    pub source: &'a EvidenceSource,
    pub lease: &'a str,
    pub verdict: &'a ScanVerdict,
    pub detected: &'a str,
    pub completed: TimestampMillis,
    pub event_id: &'a str,
}

#[derive(Clone, Debug)]
pub struct RetryScan<'a> {
    pub job: &'a ScanJob,
    pub source: &'a EvidenceSource,
    pub lease: &'a str,
    pub code: &'a str,
    pub completed: TimestampMillis,
    pub event_id: &'a str,
    pub retry_id: Option<&'a str>,
    pub retry_at: TimestampMillis,
}

/// Scanner execution port: composition binds the real ClamAV service; the
/// fail-closed default refuses every scan so the drain records a retry
/// with `ATTACHMENT_SCANNER_UNAVAILABLE` instead of sealing bytes unscanned.
pub trait EvidenceScanPort: Send + Sync {
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BillingFuture<'a, ScanVerdict, BusinessError>;
}

pub struct FailClosedEvidenceScanPort;

impl EvidenceScanPort for FailClosedEvidenceScanPort {
    fn scan<'a>(&'a self, _bytes: &'a [u8]) -> BillingFuture<'a, ScanVerdict, BusinessError> {
        Box::pin(async { Err(scanner_unavailable()) })
    }
}

/// Drain ports composition must bind, mirroring the TS `BillingEvidencePorts`
/// subset the drain loop consumes.
pub trait EvidenceDrainPorts: Send + Sync {
    fn uploads_frozen(&self) -> bool;
    fn object_bytes<'a>(
        &'a self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError>;
    fn hash(&self, bytes: &[u8]) -> String;
    fn detect(&self, bytes: &[u8], mime: &str) -> Option<String>;
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BillingFuture<'a, ScanVerdict, BusinessError>;
    fn now(&self) -> TimestampMillis;
    fn next_id(&self) -> String;
}

fn step_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        code,
        message,
    )
}

async fn scan_step(
    ports: &dyn EvidenceDrainPorts,
    source: &EvidenceSource,
) -> Result<(ScanVerdict, String), BusinessError> {
    let bytes = ports
        .object_bytes(&source.stored_key())
        .await?
        .ok_or_else(|| {
            step_error(
                "BILLING_EVIDENCE_OBJECT_MISSING",
                "Billing evidence object is missing.",
            )
        })?;
    if bytes.is_empty() || bytes.len() > MAX_EVIDENCE_BYTES {
        return Err(step_error(
            "BILLING_EVIDENCE_SIZE",
            "Billing evidence size is out of bounds.",
        ));
    }
    if ports.hash(&bytes) != source.sha256 {
        return Err(step_error(
            "BILLING_EVIDENCE_CHECKSUM",
            "Billing evidence checksum does not match.",
        ));
    }
    let detected = ports.detect(&bytes, &source.mime);
    if detected.as_deref() != Some(source.mime.as_str()) {
        return Err(step_error(
            "BILLING_EVIDENCE_MIME",
            "Billing evidence media type does not match.",
        ));
    }
    let verdict = ports.scan(&bytes).await?;
    Ok((verdict, detected.unwrap_or_default()))
}

pub async fn drain_billing_evidence_scans<R: BillingEvidenceScanRepository>(
    repository: &mut R,
    ports: &dyn EvidenceDrainPorts,
    command: &DrainEvidenceScans,
) -> Result<u32, R::Error> {
    if command.offline_migration && !ports.uploads_frozen() {
        return Err(R::Error::from(offline_scan_requires_freeze()));
    }
    let mut processed: u32 = 0;
    while processed < command.limit {
        let now = ports.now();
        let lease = format!("billing-evidence-lease-{}", ports.next_id());
        let Some(job) = repository.claim_scan(now, &lease).await? else {
            break;
        };
        let source = repository
            .scan_source(&job.evidence_id)
            .await?
            .ok_or_else(|| R::Error::from(evidence_source_missing()))?;
        repository.mark_scanning(&source.id).await?;
        match scan_step(ports, &source).await {
            Ok((verdict, detected)) => {
                let completed = ports.now();
                let event_id = format!("billing-event-{}", ports.next_id());
                repository
                    .complete_scan(&CompleteScan {
                        job: &job,
                        source: &source,
                        lease: &lease,
                        verdict: &verdict,
                        detected: &detected,
                        completed,
                        event_id: &event_id,
                    })
                    .await?;
            }
            Err(error) => {
                let completed = ports.now();
                let code = scan_retry_code(error.code);
                let event_id = format!("billing-event-{}", ports.next_id());
                let retry_id = scan_retry_allowed(job.attempt)
                    .then(|| format!("billing-scan-{}", ports.next_id()));
                let retry_at = TimestampMillis::new(
                    completed.get() + scan_backoff_ms(job.attempt),
                );
                repository
                    .retry_scan(&RetryScan {
                        job: &job,
                        source: &source,
                        lease: &lease,
                        code: &code,
                        completed,
                        event_id: &event_id,
                        retry_id: retry_id.as_deref(),
                        retry_at,
                    })
                    .await?;
            }
        }
        processed += 1;
    }
    Ok(processed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::evidence_transfer::EvidenceSource;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    type Retried = Vec<(String, String, i64, Option<String>, i64)>;

    struct FakeRepo {
        jobs: VecDeque<ScanJob>,
        source: Option<EvidenceSource>,
        completed: Mutex<Vec<String>>,
        retried: Mutex<Retried>,
        marked: Mutex<Vec<String>>,
    }

    impl FakeRepo {
        fn new(job: Option<ScanJob>) -> Self {
            let mut jobs: VecDeque<ScanJob> = VecDeque::new();
            if let Some(job) = job {
                jobs.push_back(job);
            }
            Self {
                jobs,
                source: Some(source()),
                completed: Mutex::new(Vec::new()),
                retried: Mutex::new(Vec::new()),
                marked: Mutex::new(Vec::new()),
            }
        }
        fn job(attempt: i64) -> ScanJob {
            ScanJob { id: "job-1".into(), evidence_id: "ev-1".into(), attempt }
        }
    }

    fn source() -> EvidenceSource {
        EvidenceSource {
            id: "ev-1".into(),
            holding_id: "h001".into(),
            object_key: Some("h001/quarantine/ev-1/original".into()),
            size: 3,
            sha256: "hash-ok".into(),
            source_state: "quarantined".into(),
            mime: "application/pdf".into(),
            filename: "invoice.pdf".into(),
        }
    }

    impl BillingEvidenceScanRepository for FakeRepo {
        type Error = BusinessError;

        fn claim_scan<'a>(
            &'a mut self,
            _now: TimestampMillis,
            lease: &'a str,
        ) -> BillingFuture<'a, Option<ScanJob>, Self::Error> {
            let job = self.jobs.pop_front();
            assert!(job.is_none() || lease.starts_with("billing-evidence-lease-"));
            Box::pin(async move { Ok(job) })
        }
        fn scan_source<'a>(
            &'a mut self,
            _evidence_id: &'a str,
        ) -> BillingFuture<'a, Option<EvidenceSource>, Self::Error> {
            let source = self.source.clone();
            Box::pin(async move { Ok(source) })
        }
        fn mark_scanning<'a>(
            &'a mut self,
            evidence_id: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.marked.lock().unwrap().push(evidence_id.to_owned());
            Box::pin(async { Ok(()) })
        }
        fn complete_scan<'a>(
            &'a mut self,
            facts: &'a CompleteScan<'a>,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.completed.lock().unwrap().push(format!(
                "{}:{}:{}:{}",
                facts.lease,
                facts.verdict.engine,
                facts.verdict.clean,
                facts.detected
            ));
            Box::pin(async { Ok(()) })
        }
        fn retry_scan<'a>(
            &'a mut self,
            facts: &'a RetryScan<'a>,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.retried.lock().unwrap().push((
                facts.code.to_owned(),
                facts.event_id.to_owned(),
                facts.completed.get(),
                facts.retry_id.map(str::to_owned),
                facts.retry_at.get(),
            ));
            Box::pin(async { Ok(()) })
        }
    }

    struct FakePorts {
        frozen: bool,
        bytes: Option<Vec<u8>>,
        hash: String,
        detected: Option<String>,
        verdict: Result<ScanVerdict, BusinessError>,
        scanned: Mutex<Vec<usize>>,
    }

    impl Default for FakePorts {
        fn default() -> Self {
            Self {
                frozen: true,
                bytes: Some(vec![1, 2, 3]),
                hash: "hash-ok".into(),
                detected: Some("application/pdf".into()),
                verdict: Ok(ScanVerdict {
                    clean: true,
                    engine: "Clam".into(),
                    signature: None,
                    definition_updated_at: 120,
                }),
                scanned: Mutex::new(Vec::new()),
            }
        }
    }

    impl EvidenceDrainPorts for FakePorts {
        fn uploads_frozen(&self) -> bool {
            self.frozen
        }
        fn object_bytes<'a>(
            &'a self,
            _key: &'a str,
        ) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError> {
            let bytes = self.bytes.clone();
            Box::pin(async move { Ok(bytes) })
        }
        fn hash(&self, _bytes: &[u8]) -> String {
            self.hash.clone()
        }
        fn detect(&self, _bytes: &[u8], _mime: &str) -> Option<String> {
            self.detected.clone()
        }
        fn scan<'a>(&'a self, bytes: &'a [u8]) -> BillingFuture<'a, ScanVerdict, BusinessError> {
            self.scanned.lock().unwrap().push(bytes.len());
            let verdict = self.verdict.clone();
            Box::pin(async move { verdict })
        }
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(123)
        }
        fn next_id(&self) -> String {
            "id".into()
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn drain(repo: &mut FakeRepo, ports: &FakePorts, limit: u32) -> Result<u32, BusinessError> {
        block_on(drain_billing_evidence_scans(
            repo,
            ports,
            &DrainEvidenceScans { limit, offline_migration: false },
        ))
    }

    #[test]
    fn clean_scan_completes_lease_once() {
        let mut repo = FakeRepo::new(Some(FakeRepo::job(1)));
        let ports = FakePorts::default();
        assert_eq!(drain(&mut repo, &ports, 25).unwrap(), 1);
        assert_eq!(repo.marked.lock().unwrap().as_slice(), ["ev-1"]);
        assert_eq!(
            repo.completed.lock().unwrap().as_slice(),
            ["billing-evidence-lease-id:Clam:true:application/pdf"]
        );
        assert!(repo.retried.lock().unwrap().is_empty());
        assert_eq!(ports.scanned.lock().unwrap().as_slice(), [3]);
    }

    #[test]
    fn infected_scan_completes_with_verdict() {
        let mut repo = FakeRepo::new(Some(FakeRepo::job(1)));
        let ports = FakePorts {
            verdict: Ok(ScanVerdict {
                clean: false,
                engine: "Clam".into(),
                signature: Some("Eicar".into()),
                definition_updated_at: 120,
            }),
            ..FakePorts::default()
        };
        assert_eq!(drain(&mut repo, &ports, 25).unwrap(), 1);
        assert_eq!(
            repo.completed.lock().unwrap().as_slice(),
            ["billing-evidence-lease-id:Clam:false:application/pdf"]
        );
    }

    #[test]
    fn empty_drain_never_scans() {
        let mut repo = FakeRepo::new(None);
        let ports = FakePorts::default();
        assert_eq!(drain(&mut repo, &ports, 25).unwrap(), 0);
        assert!(ports.scanned.lock().unwrap().is_empty());
        assert!(repo.completed.lock().unwrap().is_empty());
    }

    #[test]
    fn step_failures_schedule_bounded_retry_from_completed_now() {
        let cases: [(FakePorts, &str); 3] = [
            (FakePorts { bytes: None, ..FakePorts::default() }, "BILLING_EVIDENCE_OBJECT_MISSING"),
            (FakePorts { hash: "changed".into(), ..FakePorts::default() }, "BILLING_EVIDENCE_CHECKSUM"),
            (FakePorts { detected: Some("image/png".into()), ..FakePorts::default() }, "BILLING_EVIDENCE_MIME"),
        ];
        for (ports, code) in cases {
            let mut repo = FakeRepo::new(Some(FakeRepo::job(1)));
            assert_eq!(drain(&mut repo, &ports, 25).unwrap(), 1);
            assert!(repo.completed.lock().unwrap().is_empty());
            let retried = repo.retried.lock().unwrap();
            assert_eq!(retried.len(), 1);
            assert_eq!(retried[0].0, code);
            assert_eq!(retried[0].2, 123);
            assert_eq!(retried[0].3.as_deref(), Some("billing-scan-id"));
            assert_eq!(retried[0].4, 2123);
        }
    }

    #[test]
    fn sixth_attempt_seals_without_retry() {
        let mut repo = FakeRepo::new(Some(FakeRepo::job(6)));
        let ports = FakePorts { bytes: None, ..FakePorts::default() };
        assert_eq!(drain(&mut repo, &ports, 25).unwrap(), 1);
        let retried = repo.retried.lock().unwrap();
        assert_eq!(retried[0].3, None);
    }

    #[test]
    fn offline_drain_requires_upload_freeze() {
        let mut repo = FakeRepo::new(Some(FakeRepo::job(1)));
        let ports = FakePorts { frozen: false, ..FakePorts::default() };
        let err = block_on(drain_billing_evidence_scans(
            &mut repo,
            &ports,
            &DrainEvidenceScans { limit: 1, offline_migration: true },
        ))
        .unwrap_err();
        assert_eq!(err.code, "OFFLINE_BILLING_SCAN_REQUIRES_UPLOAD_FREEZE");
    }

    #[test]
    fn missing_source_aborts_without_completion() {
        let mut repo = FakeRepo::new(Some(FakeRepo::job(1)));
        repo.source = None;
        let ports = FakePorts::default();
        let err = drain(&mut repo, &ports, 25).unwrap_err();
        assert_eq!(err.code, "BILLING_EVIDENCE_SOURCE_MISSING");
        assert!(repo.completed.lock().unwrap().is_empty());
        assert!(repo.retried.lock().unwrap().is_empty());
    }

    #[test]
    fn limit_bounds_processed_attempts() {
        let mut repo = FakeRepo::new(Some(FakeRepo::job(1)));
        repo.jobs.push_back(FakeRepo::job(1));
        let ports = FakePorts::default();
        assert_eq!(drain(&mut repo, &ports, 1).unwrap(), 1);
        assert_eq!(repo.completed.lock().unwrap().len(), 1);
        assert_eq!(repo.jobs.len(), 1);
    }
}
