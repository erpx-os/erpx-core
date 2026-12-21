use super::BillingFuture;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde::{Deserialize, Serialize};

pub const MAX_DRAIN_JOBS: u32 = 25;
pub const IDEMPOTENCY_WINDOW_MILLIS: i64 = 23 * 3_600_000;
pub const ATTENTION_ATTEMPTS: i64 = 5;
pub const MAX_RETRY_DELAY_MILLIS: i64 = 3_600_000;
pub const BASE_RETRY_DELAY_MILLIS: i64 = 30_000;

pub const EXPIRED_CODE: &str = "IDEMPOTENCY_WINDOW_EXPIRED";
pub const PROGRESS_INVALID_CODE: &str = "BILLING_JOB_PROGRESS_INVALID";
pub const KIND_UNSUPPORTED_CODE: &str = "BILLING_JOB_KIND_UNSUPPORTED";
pub const PROCESSOR_UNAVAILABLE_CODE: &str = "BILLING_JOB_PROCESSOR_UNAVAILABLE";
pub const FALLBACK_CODE: &str = "STRIPE_RETRY_REQUIRED";

const TERMINAL_CODES: [&str; 8] = [
    EXPIRED_CODE,
    PROGRESS_INVALID_CODE,
    KIND_UNSUPPORTED_CODE,
    "STRIPE_TOTAL_MISMATCH",
    "PAID_INVOICE_IMMUTABLE",
    "SANDBOX_REQUIRED",
    "STRIPE_AUTHENTICATION_REQUIRED",
    "STRIPE_PERMISSION_REQUIRED",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BillingJobFacts {
    pub id: String,
    pub holding_id: String,
    pub invoice_id: String,
    pub kind: String,
    pub progress_json: String,
    pub attempts: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct JobProgress {
    pub created: bool,
    pub items: u32,
    pub finalized: bool,
    pub sent: bool,
    pub operation_at: Option<i64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DrainOutcome {
    pub claimed: u32,
    pub completed: u32,
    pub rescheduled: u32,
    pub attention: u32,
    pub skipped_locked: bool,
}

fn holding_required() -> BusinessError {
    BusinessError::invalid(
        "BILLING_JOB_HOLDING_REQUIRED",
        "Billing job Holding is required.",
    )
}

fn progress_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        PROGRESS_INVALID_CODE,
        "Billing job progress is invalid.",
    )
}

fn processor_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        PROCESSOR_UNAVAILABLE_CODE,
        "Billing job processor is unavailable.",
    )
}

pub fn progress_json(progress: &JobProgress) -> Result<String, BusinessError> {
    serde_json::to_string(progress).map_err(|_| progress_invalid())
}

pub fn parse_progress(raw: &str) -> Result<JobProgress, BusinessError> {
    serde_json::from_str(raw).map_err(|_| progress_invalid())
}

pub fn window_expired(progress: &JobProgress, now: TimestampMillis) -> bool {
    progress
        .operation_at
        .is_some_and(|at| now.get().saturating_sub(at) > IDEMPOTENCY_WINDOW_MILLIS)
}

pub fn invoice_key(invoice_id: &str) -> String {
    format!("erpx-invoice-{invoice_id}")
}

pub fn line_key(invoice_id: &str, index: u32) -> String {
    format!("{}-line-{index}", invoice_key(invoice_id))
}

pub fn configure_key(invoice_id: &str, mode: &str) -> String {
    format!("erpx-configure-{invoice_id}-{mode}")
}

pub fn finalize_key(invoice_id: &str) -> String {
    format!("erpx-finalize-{invoice_id}")
}

pub fn collect_key(invoice_id: &str) -> String {
    format!("erpx-collect-{invoice_id}")
}

pub fn send_key(invoice_id: &str) -> String {
    format!("erpx-send-{invoice_id}")
}

pub fn void_key(invoice_id: &str) -> String {
    format!("erpx-void-{invoice_id}")
}

pub fn manual_key(job_id: &str) -> String {
    format!("erpx-manual-{job_id}")
}

pub fn retry_code(raw: &str) -> String {
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
        raw.to_owned()
    } else {
        FALLBACK_CODE.to_owned()
    }
}

pub fn retry_at(now: TimestampMillis, attempts: i64) -> TimestampMillis {
    let shift = attempts.clamp(0, 20) as u32;
    let delay = BASE_RETRY_DELAY_MILLIS
        .checked_shl(shift)
        .unwrap_or(i64::MAX)
        .min(MAX_RETRY_DELAY_MILLIS);
    TimestampMillis::new(now.get().saturating_add(delay))
}

pub fn reschedule_state(attempts: i64, code: &str) -> &'static str {
    if attempts >= ATTENTION_ATTEMPTS || TERMINAL_CODES.contains(&code) {
        "attention"
    } else {
        "pending"
    }
}

pub fn known_kind(kind: &str) -> bool {
    matches!(kind, "issue" | "void" | "manual")
}

pub trait BillingJobRepository: Send {
    type Error: From<BusinessError> + Send;

    fn try_lock<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn unlock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error>;
    fn pending_jobs<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
        limit: u32,
    ) -> BillingFuture<'a, Vec<BillingJobFacts>, Self::Error>;
    fn retain_progress<'a>(
        &'a mut self,
        job_id: &'a str,
        progress_json: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn complete_job<'a>(
        &'a mut self,
        job_id: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn reschedule_job<'a>(
        &'a mut self,
        job_id: &'a str,
        state: &'a str,
        next_at: TimestampMillis,
        code: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
}

pub trait BillingJobProcessor: Send + Sync {
    fn process<'a>(
        &'a self,
        job: &'a BillingJobFacts,
        progress: &'a JobProgress,
        now: TimestampMillis,
    ) -> BillingFuture<'a, JobProgress, BusinessError>;
}

pub struct FailClosedBillingJobProcessor;

impl BillingJobProcessor for FailClosedBillingJobProcessor {
    fn process<'a>(
        &'a self,
        _job: &'a BillingJobFacts,
        _progress: &'a JobProgress,
        _now: TimestampMillis,
    ) -> BillingFuture<'a, JobProgress, BusinessError> {
        Box::pin(async { Err(processor_unavailable()) })
    }
}

async fn reschedule<R: BillingJobRepository>(
    repository: &mut R,
    job: &BillingJobFacts,
    now: TimestampMillis,
    code: &str,
    outcome: &mut DrainOutcome,
) -> Result<(), R::Error> {
    let state = reschedule_state(job.attempts, code);
    repository
        .reschedule_job(&job.id, state, retry_at(now, job.attempts), code)
        .await?;
    outcome.rescheduled += 1;
    if state == "attention" {
        outcome.attention += 1;
    }
    Ok(())
}

async fn run_jobs<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    jobs: Vec<BillingJobFacts>,
    now: TimestampMillis,
    outcome: &mut DrainOutcome,
) -> Result<(), R::Error> {
    outcome.claimed = jobs.len() as u32;
    for job in &jobs {
        if !known_kind(&job.kind) {
            reschedule(
                repository,
                job,
                now,
                KIND_UNSUPPORTED_CODE,
                outcome,
            )
            .await?;
            continue;
        }
        let mut progress = match parse_progress(&job.progress_json) {
            Ok(progress) => progress,
            Err(_) => {
                reschedule(
                    repository,
                    job,
                    now,
                    PROGRESS_INVALID_CODE,
                    outcome,
                )
                .await?;
                continue;
            }
        };
        if window_expired(&progress, now) {
            reschedule(repository, job, now, EXPIRED_CODE, outcome).await?;
            continue;
        }
        if progress.operation_at.is_none() {
            progress.operation_at = Some(now.get());
            let raw = progress_json(&progress).map_err(R::Error::from)?;
            repository.retain_progress(&job.id, &raw).await?;
        }
        match processor.process(job, &progress, now).await {
            Ok(mut next) => {
                if next.operation_at.is_none() {
                    next.operation_at = progress.operation_at;
                }
                let raw = progress_json(&next).map_err(R::Error::from)?;
                repository.retain_progress(&job.id, &raw).await?;
                if window_expired(&next, now) {
                    reschedule(repository, job, now, EXPIRED_CODE, outcome).await?;
                } else {
                    repository.complete_job(&job.id).await?;
                    outcome.completed += 1;
                }
            }
            Err(error) => {
                let code = retry_code(error.code);
                reschedule(repository, job, now, &code, outcome).await?;
            }
        }
    }
    Ok(())
}

pub async fn drain_billing_jobs<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    now: TimestampMillis,
    limit: u32,
) -> Result<DrainOutcome, R::Error> {
    if holding_id.trim().is_empty() {
        return Err(R::Error::from(holding_required()));
    }
    if limit == 0 {
        return Ok(DrainOutcome::default());
    }
    let effective = limit.min(MAX_DRAIN_JOBS);
    let key = format!("billing:{holding_id}");
    if !repository.try_lock(&key).await? {
        return Ok(DrainOutcome {
            skipped_locked: true,
            ..DrainOutcome::default()
        });
    }
    let outcome = run_claimed(repository, processor, holding_id, now, effective).await;
    let unlocked = repository.unlock(&key).await;
    match (outcome, unlocked) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(outcome), Ok(())) => Ok(outcome),
    }
}

async fn run_claimed<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    now: TimestampMillis,
    limit: u32,
) -> Result<DrainOutcome, R::Error> {
    let mut jobs = repository.pending_jobs(holding_id, now, limit).await?;
    jobs.truncate(limit as usize);
    let mut outcome = DrainOutcome::default();
    run_jobs(repository, processor, jobs, now, &mut outcome).await?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    fn job(id: &str, kind: &str, attempts: i64, progress_json: &str) -> BillingJobFacts {
        BillingJobFacts {
            id: id.into(),
            holding_id: "h001".into(),
            invoice_id: "inv-1".into(),
            kind: kind.into(),
            progress_json: progress_json.into(),
            attempts,
        }
    }

    struct FakeRepo {
        locked: bool,
        jobs: VecDeque<BillingJobFacts>,
        log: Mutex<Vec<String>>,
    }

    impl FakeRepo {
        fn new(jobs: Vec<BillingJobFacts>) -> Self {
            Self {
                locked: true,
                jobs: jobs.into(),
                log: Mutex::new(Vec::new()),
            }
        }
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl BillingJobRepository for FakeRepo {
        type Error = BusinessError;

        fn try_lock<'a>(
            &'a mut self,
            key: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.log.lock().unwrap().push(format!("lock:{key}"));
            let locked = self.locked;
            Box::pin(async move { Ok(locked) })
        }
        fn unlock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
            self.log.lock().unwrap().push(format!("unlock:{key}"));
            Box::pin(async { Ok(()) })
        }
        fn pending_jobs<'a>(
            &'a mut self,
            holding_id: &'a str,
            _now: TimestampMillis,
            limit: u32,
        ) -> BillingFuture<'a, Vec<BillingJobFacts>, Self::Error> {
            self.log
                .lock()
                .unwrap()
                .push(format!("pending:{holding_id}:{limit}"));
            let jobs: Vec<BillingJobFacts> = self.jobs.drain(..).collect();
            Box::pin(async move { Ok(jobs) })
        }
        fn retain_progress<'a>(
            &'a mut self,
            job_id: &'a str,
            progress_json: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log
                .lock()
                .unwrap()
                .push(format!("retain:{job_id}:{progress_json}"));
            Box::pin(async { Ok(()) })
        }
        fn complete_job<'a>(
            &'a mut self,
            job_id: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log.lock().unwrap().push(format!("complete:{job_id}"));
            Box::pin(async { Ok(()) })
        }
        fn reschedule_job<'a>(
            &'a mut self,
            job_id: &'a str,
            state: &'a str,
            next_at: TimestampMillis,
            code: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log.lock().unwrap().push(format!(
                "reschedule:{job_id}:{state}:{}:{code}",
                next_at.get()
            ));
            Box::pin(async { Ok(()) })
        }
    }

    struct FakeProcessor {
        seen: Mutex<Vec<(String, String, Option<i64>, u32)>>,
        fail: Option<BusinessError>,
        ret_expired: bool,
    }

    impl FakeProcessor {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                fail: None,
                ret_expired: false,
            }
        }
        fn failing(code: &'static str) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                fail: Some(BusinessError::new(
                    FailureKind::Unavailable,
                    code,
                    "fake failure",
                )),
                ret_expired: false,
            }
        }
        fn expired_return() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                fail: None,
                ret_expired: true,
            }
        }
    }

    impl BillingJobProcessor for FakeProcessor {
        fn process<'a>(
            &'a self,
            job: &'a BillingJobFacts,
            progress: &'a JobProgress,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, JobProgress, BusinessError> {
            self.seen.lock().unwrap().push((
                job.id.clone(),
                job.kind.clone(),
                progress.operation_at,
                progress.items,
            ));
            let fail = self.fail.clone();
            let ret_expired = self.ret_expired;
            Box::pin(async move {
                match fail {
                    Some(error) => Err(error),
                    None => {
                        let mut next = JobProgress {
                            items: progress.items + 1,
                            finalized: true,
                            ..progress.clone()
                        };
                        if ret_expired {
                            next.operation_at =
                                Some(NOW - IDEMPOTENCY_WINDOW_MILLIS - 1);
                        }
                        Ok(next)
                    }
                }
            })
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn drain(
        repo: &mut FakeRepo,
        processor: &dyn BillingJobProcessor,
        limit: u32,
    ) -> Result<DrainOutcome, BusinessError> {
        block_on(drain_billing_jobs(
            repo,
            processor,
            "h001",
            TimestampMillis::new(NOW),
            limit,
        ))
    }

    #[test]
    fn completes_two_jobs_stamping_progress_before_processing() {
        let mut repo = FakeRepo::new(vec![
            job("job-1", "issue", 0, "{}"),
            job("job-2", "void", 0, "{}"),
        ]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.claimed, 2);
        assert_eq!(outcome.completed, 2);
        assert_eq!(outcome.rescheduled, 0);
        assert_eq!(
            processor.seen.lock().unwrap().as_slice(),
            [
                ("job-1".into(), "issue".into(), Some(NOW), 0),
                ("job-2".into(), "void".into(), Some(NOW), 0),
            ]
        );
        let log = repo.log();
        assert_eq!(log[0], "lock:billing:h001");
        assert_eq!(log[1], "pending:h001:25");
        assert!(
            log[2].starts_with("retain:job-1:")
                && log[2].contains(&format!("\"operationAt\":{NOW}"))
        );
        assert_eq!(log[4], "complete:job-1");
        assert_eq!(log[7], "complete:job-2");
        assert_eq!(log[8], "unlock:billing:h001");
    }

    #[test]
    fn locked_holding_claims_nothing() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        repo.locked = false;
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(
            outcome,
            DrainOutcome {
                skipped_locked: true,
                ..DrainOutcome::default()
            }
        );
        assert_eq!(repo.log().as_slice(), ["lock:billing:h001"]);
        assert!(processor.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn claim_is_bounded_by_limit_and_max() {
        let mut repo = FakeRepo::new(vec![
            job("job-1", "issue", 0, "{}"),
            job("job-2", "issue", 0, "{}"),
        ]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 1).unwrap();
        assert_eq!(outcome.claimed, 1);
        assert_eq!(repo.log()[1], "pending:h001:1");
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &processor, 100).unwrap();
        assert_eq!(outcome.claimed, 1);
        assert_eq!(repo.log()[1], "pending:h001:25");
    }

    #[test]
    fn zero_limit_touches_nothing() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let processor = FakeProcessor::ok();
        assert_eq!(drain(&mut repo, &processor, 0).unwrap(), DrainOutcome::default());
        assert!(repo.log().is_empty());
    }

    #[test]
    fn expired_window_is_never_replayed() {
        let old = NOW - IDEMPOTENCY_WINDOW_MILLIS - 1;
        let raw = format!("{{\"operationAt\":{old}}}");
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 1, &raw)]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.attention, 1);
        assert!(processor.seen.lock().unwrap().is_empty());
        assert_eq!(
            repo.log()[2],
            format!("reschedule:job-1:attention:{}:{EXPIRED_CODE}", NOW + 60_000)
        );
    }

    #[test]
    fn expired_returned_progress_is_retained_not_completed() {
        let processor = FakeProcessor::expired_return();
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.claimed, 1);
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.rescheduled, 1);
        assert_eq!(outcome.attention, 1);
        assert_eq!(processor.seen.lock().unwrap().len(), 1);
        let log = repo.log();
        let old = NOW - IDEMPOTENCY_WINDOW_MILLIS - 1;
        assert!(
            log[3].starts_with("retain:job-1:")
                && log[3].contains(&format!("\"operationAt\":{old}"))
                && log[3].contains("\"finalized\":true")
        );
        assert_eq!(
            log[4],
            format!("reschedule:job-1:attention:{}:{EXPIRED_CODE}", NOW + 30_000)
        );
        assert!(!log.iter().any(|entry| entry == "complete:job-1"));
        assert_eq!(log[5], "unlock:billing:h001");
    }

    #[test]
    fn invalid_progress_and_unknown_kind_never_reach_processor() {
        let mut repo = FakeRepo::new(vec![
            job("job-1", "issue", 0, "not json"),
            job("job-2", "refund", 0, "{}"),
        ]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.attention, 2);
        assert!(processor.seen.lock().unwrap().is_empty());
        let log = repo.log();
        assert!(
            log[2].starts_with("reschedule:job-1:attention:")
                && log[2].ends_with(PROGRESS_INVALID_CODE)
        );
        assert!(
            log[3].starts_with("reschedule:job-2:attention:")
                && log[3].ends_with(KIND_UNSUPPORTED_CODE)
        );
    }

    #[test]
    fn failures_reschedule_with_backoff_sanitized_code_and_attention() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 1, "{}")]);
        let processor = FakeProcessor::failing("STRIPE_TIMEOUT");
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.rescheduled, 1);
        assert_eq!(outcome.attention, 0);
        assert_eq!(
            repo.log()[3],
            format!("reschedule:job-1:pending:{}:STRIPE_TIMEOUT", NOW + 60_000)
        );
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 5, "{}")]);
        let processor = FakeProcessor::failing("boom");
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.attention, 1);
        assert_eq!(
            repo.log()[3],
            format!(
                "reschedule:job-1:attention:{}:{FALLBACK_CODE}",
                NOW + 960_000
            )
        );
    }

    #[test]
    fn fail_closed_processor_applies_no_effects() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &FailClosedBillingJobProcessor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.rescheduled, 1);
        assert!(
            repo.log()[3].ends_with(PROCESSOR_UNAVAILABLE_CODE)
        );
    }

    #[test]
    fn idempotency_keys_match_retained_ts() {
        assert_eq!(invoice_key("inv-1"), "erpx-invoice-inv-1");
        assert_eq!(line_key("inv-1", 2), "erpx-invoice-inv-1-line-2");
        assert_eq!(
            configure_key("inv-1", "auto"),
            "erpx-configure-inv-1-auto"
        );
        assert_eq!(finalize_key("inv-1"), "erpx-finalize-inv-1");
        assert_eq!(collect_key("inv-1"), "erpx-collect-inv-1");
        assert_eq!(send_key("inv-1"), "erpx-send-inv-1");
        assert_eq!(void_key("inv-1"), "erpx-void-inv-1");
        assert_eq!(manual_key("job-9"), "erpx-manual-job-9");
    }

    #[test]
    fn retry_helpers_match_ts_formulas() {
        assert_eq!(retry_code("ABC_DEF"), "ABC_DEF");
        assert_eq!(retry_code("abc"), FALLBACK_CODE);
        assert_eq!(retry_code(""), FALLBACK_CODE);
        assert_eq!(retry_code("A1"), FALLBACK_CODE);
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 0).get(),
            NOW + 30_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 9).get(),
            NOW + 3_600_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 5).get(),
            NOW + 960_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 6).get(),
            NOW + 1_920_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 7).get(),
            NOW + 3_600_000
        );
        assert_eq!(reschedule_state(4, "STRIPE_TIMEOUT"), "pending");
        assert_eq!(reschedule_state(5, "STRIPE_TIMEOUT"), "attention");
        assert_eq!(reschedule_state(0, "PAID_INVOICE_IMMUTABLE"), "attention");
    }
}
