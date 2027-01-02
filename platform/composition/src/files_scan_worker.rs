//! Bounded runtime loop for explicitly configured, Field-only Files scanners.
//! Each worker owns one reviewed Holding/Company scope; no request chooses it.
use crate::attachment_scan_worker::{
    NativeFilesScanConfiguration, NativeFilesScanWorker, assemble_native_field_files_scan,
    assemble_native_project_files_scan,
};
use crate::files_system_scan::DevelopmentFilesScanConfiguration;
use erpx_files_server::public::attachment_scan::{AttachmentScanRunOutcome, AttachmentScanScope};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::{collections::BTreeSet, future::Future, sync::Arc, time::Duration};

/// Explicit reviewed startup targets, never an HTTP or deserialized authority.
pub struct FieldFilesScanTarget {
    pub databases: DevelopmentFilesScanConfiguration,
    pub providers: NativeFilesScanConfiguration,
}

/// Assembles actual leased transactions and real providers; a partial failure
/// closes every previously opened worker before returning a redacted error.
pub async fn assemble_field_files_scan_workers<C: Clock + Send + Sync + 'static>(
    targets: Vec<FieldFilesScanTarget>,
    clock: Arc<C>,
) -> Result<Vec<NativeFilesScanWorker<C>>, PgTransactionError<BusinessError>> {
    check_scopes(
        &targets
            .iter()
            .map(|target| target.databases.scope().clone())
            .collect::<Vec<_>>(),
    )?;
    let mut workers = Vec::with_capacity(targets.len());
    for target in targets {
        match assemble_native_field_files_scan(target.databases, target.providers, clock.clone())
            .await
        {
            Ok(worker) => workers.push(worker),
            Err(error) => {
                for worker in workers {
                    worker.close().await;
                }
                return Err(error);
            }
        }
    }
    Ok(workers)
}

pub async fn assemble_project_files_scan_workers<C: Clock + Send + Sync + 'static>(
    targets: Vec<FieldFilesScanTarget>,
    clock: Arc<C>,
) -> Result<Vec<NativeFilesScanWorker<C>>, PgTransactionError<BusinessError>> {
    check_scopes(
        &targets
            .iter()
            .map(|target| target.databases.scope().clone())
            .collect::<Vec<_>>(),
    )?;
    let mut workers = Vec::with_capacity(targets.len());
    for target in targets {
        match assemble_native_project_files_scan(target.databases, target.providers, clock.clone())
            .await
        {
            Ok(worker) => workers.push(worker),
            Err(error) => {
                for worker in workers {
                    worker.close().await;
                }
                return Err(error);
            }
        }
    }
    Ok(workers)
}

fn check_scopes(
    scopes: &[AttachmentScanScope],
) -> Result<(), PgTransactionError<BusinessError>> {
    let mut seen = BTreeSet::new();
    if scopes.is_empty()
        || scopes.len() > 64
        || scopes.iter().any(|scope| {
            !seen.insert((
                scope.holding_id.as_str().to_owned(),
                scope.company_id.as_str().to_owned(),
            ))
        })
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FIELD_FILES_WORKER_TARGET_INVALID",
            "The configured Field file scanner is unavailable.",
        )
        .into());
    }
    Ok(())
}

/// Stop admission on shutdown, let the in-flight provider observe cancellation,
/// then drain provider processes and close all owned database pools.
pub async fn run_field_files_scan_workers<C: Clock + Send + Sync + 'static>(
    workers: Vec<NativeFilesScanWorker<C>>,
    shutdown: impl Future<Output = ()> + Send,
) {
    run_field_files_workers(workers, Vec::new(), shutdown).await;
}
/// The combined jobs entrypoint drains each admitted cleanup turn before
/// shutdown; irreversible filesystem work is never selected away or replayed.
pub async fn run_field_files_workers<C: Clock + Send + Sync + 'static>(
    workers: Vec<NativeFilesScanWorker<C>>,
    mut cleanup: Vec<crate::field_files_cleanup_worker::FieldFilesCleanupWorker<C>>,
    shutdown: impl Future<Output = ()> + Send,
) {
    tokio::pin!(shutdown);
    'worker: loop {
        let mut worked = false;
        for worker in &workers {
            let candidate = tokio::select! {
                _ = &mut shutdown => break 'worker,
                result = async {
                    if worker.is_field_only() {
                        worker.next_field_candidate().await
                    } else {
                        worker.next_project_candidate().await
                    }
                } => match result {
                    Ok(Some(value)) => value,
                    Ok(None) => continue,
                    Err(_) => { eprintln!("files scan candidate unavailable"); continue; },
                },
            };
            let next = worker.run_next(Some(&candidate));
            tokio::pin!(next);
            let result = tokio::select! {
                _ = &mut shutdown => {
                    for owned in &workers { owned.request_shutdown(); }
                    let _ = next.await;
                    break 'worker;
                },
                result = &mut next => result,
            };
            match result {
                Ok(AttachmentScanRunOutcome::NoWork) => {}
                Ok(AttachmentScanRunOutcome::Settled(_)) => worked = true,
                Ok(AttachmentScanRunOutcome::Interrupted) => {}
                Err(_) => eprintln!("field files scan iteration unavailable"),
            }
        }
        for cleaner in &mut cleanup {
            tokio::select! {
                biased;
                _=&mut shutdown=>break 'worker,
                _=std::future::ready(())=>{},
            }
            if cleaner.run_once().await.is_err() {
                eprintln!("field files cleanup turn unavailable");
            }
        }
        tokio::select! {
            _ = &mut shutdown => break,
            _ = tokio::time::sleep(Duration::from_millis(if worked { 10 } else { 1000 })) => {},
        }
    }
    for cleaner in cleanup {
        cleaner.writer().stop();
        cleaner.writer().drain().await;
    }
    for worker in &workers {
        worker.request_shutdown();
    }
    for worker in workers {
        worker.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};

    fn scope(holding: &str, company: &str) -> AttachmentScanScope {
        AttachmentScanScope {
            holding_id: HoldingId::new(holding).unwrap(),
            company_id: CompanyId::new(company).unwrap(),
        }
    }

    #[test]
    fn scope_validation_rejects_empty_duplicate_and_over_limit() {
        assert!(check_scopes(&[]).is_err());
        assert!(check_scopes(&[scope("h001", "c001")]).is_ok());
        assert!(check_scopes(&[scope("h001", "c001"), scope("h001", "c001")]).is_err());
        assert!(check_scopes(&[scope("h001", "c001"), scope("h001", "c002")]).is_ok());
        assert!(check_scopes(&[scope("h001", "c001"), scope("h002", "c001")]).is_ok());
        let many: Vec<_> = (0..65)
            .map(|i| scope("h001", &format!("c{i:03}")))
            .collect();
        assert!(check_scopes(&many).is_err());
        let exact: Vec<_> = (0..64)
            .map(|i| scope("h001", &format!("c{i:03}")))
            .collect();
        assert!(check_scopes(&exact).is_ok());
    }
}
