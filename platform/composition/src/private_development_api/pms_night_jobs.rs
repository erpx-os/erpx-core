use crate::pms::PmsService;
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub const INTERVAL: Duration = Duration::from_secs(30);
const MIN_INTERVAL: Duration = Duration::from_secs(1);
const MAX_INTERVAL: Duration = Duration::from_secs(300);
const MAX_BACKOFF: Duration = Duration::from_secs(300);

type PollFuture = Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send>>;

pub struct Target<C> {
    service: Arc<PmsService<C>>,
    holding: HoldingId,
    company: CompanyId,
}

impl<C: Clock + Send + Sync + 'static> Target<C> {
    pub fn installed(
        service: Arc<PmsService<C>>,
        holding: HoldingId,
        company: CompanyId,
    ) -> Option<Self> {
        if service.company() != &company {
            return None;
        }
        Some(Self {
            service,
            holding,
            company,
        })
    }
}

pub struct Handle {
    stop: Option<tokio::sync::watch::Sender<bool>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

fn bounded(interval: Duration) -> Duration {
    if interval < MIN_INTERVAL {
        MIN_INTERVAL
    } else if interval > MAX_INTERVAL {
        MAX_INTERVAL
    } else {
        interval
    }
}

fn error_delay(interval: Duration, consecutive_errors: u32) -> Duration {
    let interval = bounded(interval);
    let ceiling = MAX_BACKOFF.max(interval);
    let mut delay = interval;
    for _ in 1..consecutive_errors {
        delay = match delay.checked_mul(2) {
            Some(next) => next.min(ceiling),
            None => ceiling,
        };
        if delay >= ceiling {
            break;
        }
    }
    delay.min(ceiling).max(interval)
}

fn claim(
    seen: &mut BTreeSet<(HoldingId, CompanyId)>,
    holding: &HoldingId,
    company: &CompanyId,
) -> bool {
    seen.insert((holding.clone(), company.clone()))
}

pub fn register<C: Clock + Send + Sync + 'static>(targets: Vec<Target<C>>) -> Option<Handle> {
    let mut seen = BTreeSet::new();
    let mut kept = Vec::new();
    for target in targets {
        if claim(&mut seen, &target.holding, &target.company) {
            kept.push(target);
        }
    }
    if kept.is_empty() {
        return None;
    }
    let targets = Arc::new(kept);
    let poll: Box<dyn FnMut() -> PollFuture + Send + 'static> = Box::new(move || {
        let targets = Arc::clone(&targets);
        Box::pin(async move {
            let mut first_error: Option<BusinessError> = None;
            for target in targets.iter() {
                match target.service.drain_night_audit_installed().await {
                    Ok(report) => {
                        if report.completed + report.blocked + report.retry > 0 {
                            eprintln!(
                                "{{\"event\":\"pms_night_drain\",\"holding\":\"{}\",\"company\":\"{}\",\"read\":{},\"completed\":{},\"blocked\":{},\"retry\":{},\"skipped\":{}}}",
                                target.holding.as_str(),
                                target.company.as_str(),
                                report.read,
                                report.completed,
                                report.blocked,
                                report.retry,
                                report.skipped
                            );
                        }
                    }
                    Err(error) => {
                        eprintln!(
                            "{{\"event\":\"pms_night_drain_failed\",\"holding\":\"{}\",\"company\":\"{}\",\"code\":\"{}\"}}",
                            target.holding.as_str(),
                            target.company.as_str(),
                            error.code
                        );
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                }
            }
            match first_error {
                Some(error) => Err(error),
                None => Ok(()),
            }
        })
    });
    Some(Handle::start_with(INTERVAL, poll))
}

impl Handle {
    fn start_with(
        interval: Duration,
        mut poll: Box<dyn FnMut() -> PollFuture + Send + 'static>,
    ) -> Self {
        let interval = bounded(interval);
        let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(async move {
            let mut consecutive_errors: u32 = 0;
            let mut first = true;
            loop {
                if *stop_rx.borrow() {
                    break;
                }
                if !first {
                    let delay = if consecutive_errors == 0 {
                        interval
                    } else {
                        error_delay(interval, consecutive_errors)
                    };
                    tokio::select! {
                        _ = stop_rx.changed() => break,
                        _ = tokio::time::sleep(delay) => {}
                    }
                }
                first = false;
                if *stop_rx.borrow() {
                    break;
                }
                match poll().await {
                    Ok(()) => consecutive_errors = 0,
                    Err(error) => {
                        consecutive_errors = consecutive_errors.saturating_add(1);
                        eprintln!("pms night drain poll failed: {}; retrying", error.code);
                    }
                }
            }
        });
        Self {
            stop: Some(stop_tx),
            task: Some(task),
        }
    }

    pub fn is_running(&self) -> bool {
        self.task.as_ref().is_some_and(|task| !task.is_finished())
    }

    pub async fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(true);
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_without_targets_starts_no_job() {
        assert!(
            register::<erpx_identity_access_server::public::SystemAccountClock>(Vec::new())
                .is_none()
        );
    }

    #[test]
    fn bounded_interval_clamps_to_min_and_max() {
        assert_eq!(bounded(Duration::ZERO), MIN_INTERVAL);
        assert_eq!(bounded(Duration::from_millis(1)), MIN_INTERVAL);
        assert_eq!(bounded(Duration::from_secs(30)), Duration::from_secs(30));
        assert_eq!(bounded(Duration::from_secs(3_600)), MAX_INTERVAL);
    }

    #[test]
    fn error_delay_backs_off_and_caps() {
        assert_eq!(
            error_delay(Duration::from_secs(30), 1),
            Duration::from_secs(30)
        );
        assert_eq!(
            error_delay(Duration::from_secs(30), 2),
            Duration::from_secs(60)
        );
        assert_eq!(
            error_delay(Duration::from_secs(30), 3),
            Duration::from_secs(120)
        );
        assert_eq!(error_delay(Duration::from_secs(30), 64), MAX_BACKOFF);
        assert_eq!(error_delay(Duration::from_millis(1), 64), MAX_BACKOFF);
    }

    #[test]
    fn duplicate_tenant_claims_once() {
        let holding = HoldingId::new("h001").unwrap();
        let company = CompanyId::new("acme-co").unwrap();
        let other = CompanyId::new("north-co").unwrap();
        let mut seen = BTreeSet::new();
        assert!(claim(&mut seen, &holding, &company));
        assert!(!claim(&mut seen, &holding, &company));
        assert!(claim(&mut seen, &holding, &other));
    }

    #[tokio::test]
    async fn worker_polls_then_stops_on_handle_shutdown() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let mut handle = Handle::start_with(
            Duration::from_millis(1),
            Box::new(move || -> PollFuture {
                let counter = Arc::clone(&counter);
                Box::pin(async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            }),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while calls.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(calls.load(Ordering::SeqCst) >= 1);
        assert!(handle.is_running());
        handle.stop().await;
        assert!(!handle.is_running());
        handle.stop().await;
        assert!(!handle.is_running());
    }

    #[tokio::test]
    async fn worker_repolls_after_bounded_interval() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let mut handle = Handle::start_with(
            Duration::from_millis(1),
            Box::new(move || -> PollFuture {
                let counter = Arc::clone(&counter);
                Box::pin(async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            }),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while calls.load(Ordering::SeqCst) < 2 && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(calls.load(Ordering::SeqCst) >= 2);
        handle.stop().await;
        assert!(!handle.is_running());
    }
}
