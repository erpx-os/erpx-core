//! Explicit Field Files assembly from registered leased development resources.
use super::*;
use crate::{
    field_attachment_intake_http::{
        FieldIntakeProviderReadiness, FieldIntakeProviderStatus, FieldIntakeTarget,
        field_intake_router,
    },
    field_files_runtime_configuration::parse_field_files_runtime_configuration,
    field_upload_http::{FieldUploadTarget, field_upload_router},
    files_scan_native::{NativeFilesScanWorker, assemble_native_project_files_scan},
    files_scan_worker::{
        FieldFilesScanTarget, assemble_field_files_scan_workers, run_field_files_workers,
    },
    files_system_scan::DevelopmentFilesScanConfiguration,
    service_company_ownership::ServiceCompanyOwnership,
};
use erpx_files_server::public::{
    attachment_scan::{AttachmentScanScope, LocalSanitizationStore},
    field_visit_upload::LocalFieldQuarantineWriter,
};

struct HoldingReadiness(Vec<NativeFilesScanWorker<SharedClock>>);
impl FieldIntakeProviderReadiness for HoldingReadiness {
    fn probe(
        &self,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        FieldIntakeProviderStatus,
                        erpx_platform_shared_server::public::BusinessError,
                    >,
                > + Send
                + '_,
        >,
    > {
        Box::pin(async move {
            let mut status = FieldIntakeProviderStatus {
                scanner_enabled: true,
                scanner_ready: true,
                preview_ready: true,
            };
            for worker in &self.0 {
                let s = worker.probe().await?;
                status.scanner_enabled &= s.scanner_enabled;
                status.scanner_ready &= s.scanner_ready;
                status.preview_ready &= s.preview_ready;
            }
            Ok(status)
        })
    }
}
fn files_boot_guard(isolated_present: bool) -> Result<(), &'static str> {
    if isolated_present {
        return Err("ISOLATED_FILES_CUTOVER_UNAVAILABLE");
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct FinanceWithdrawalBindings {
    pub(super) payment: Vec<crate::finance_journal_create::FinanceJournalCreateConfiguration>,
    pub(super) journal: Vec<crate::finance_journal_create::FinanceJournalCreateConfiguration>,
}

pub(super) async fn assemble(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<
    (
        Router,
        Vec<NativeFilesScanWorker<SharedClock>>,
        BTreeSet<(String, String)>,
        BTreeMap<HoldingId, Arc<LocalFieldQuarantineWriter>>,
        FinanceWithdrawalBindings,
    ),
    &'static str,
> {
    let Some(raw) = &config.field_files_providers else {
        return Ok((
            Router::new(),
            Vec::new(),
            BTreeSet::new(),
            BTreeMap::new(),
            FinanceWithdrawalBindings::default(),
        ));
    };
    files_boot_guard(super::isolated_files_database()?.is_some())?;
    if pools.len() != config.holdings.len() + 1 {
        return Err("FIELD_FILES_DATABASES_INVALID");
    }
    eprintln!("FFA_72_BEFORE");
    let bytes = serde_json::to_vec(raw).map_err(|e| {
        eprintln!("FFA_72_SERDE {{e}}");
        "FIELD_FILES_CONFIGURATION_INVALID"
    })?;
    let targets = parse_field_files_runtime_configuration(&bytes, &config.holdings_registry)
        .map_err(|e| {
            eprintln!("FFA_74_PARSE {{e:?}}");
            "FIELD_FILES_CONFIGURATION_INVALID"
        })?;
    let reviewed = config
        .holdings
        .iter()
        .map(|h| (h.registration.write_binding.clone(), h.database.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut grouped: BTreeMap<HoldingId, (BTreeSet<CompanyId>, std::path::PathBuf, Vec<usize>)> =
        BTreeMap::new();
    let mut scan_targets = Vec::new();
    let mut project_scan_targets = Vec::new();
    eprintln!("FFA_LOOP_START");
    for t in targets {
        let h = config
            .holdings
            .iter()
            .find(|h| h.registration.holding_id == t.holding_id)
            .ok_or_else(|| {
                eprintln!("FFA_89_HOLDING");
                "FIELD_FILES_CONFIGURATION_INVALID"
            })?;
        let root = t
            .providers
            .files_roots
            .get(&h.registration.files_binding)
            .ok_or_else(|| {
                eprintln!("FFA_94_ROOT");
                "FIELD_FILES_CONFIGURATION_INVALID"
            })?
            .clone();
        let entry = grouped
            .entry(t.holding_id.clone())
            .or_insert_with(|| (BTreeSet::new(), root.clone(), Vec::new()));
        if entry.1 != root || !entry.0.insert(t.company_id.clone()) {
            eprintln!("FFA_100_GROUP");
            return Err("FIELD_FILES_CONFIGURATION_INVALID");
        }
        entry.2.push(scan_targets.len());
        let databases = DevelopmentFilesScanConfiguration::from_runtime(
            config.control.clone(),
            reviewed.clone(),
            config.holdings_registry.clone(),
            AttachmentScanScope {
                holding_id: t.holding_id,
                company_id: t.company_id,
            },
        )
        .map_err(|e| {
            eprintln!("FFA_112_SCANCFG {{e:?}}");
            "FIELD_FILES_CONFIGURATION_INVALID"
        })?;
        scan_targets.push(FieldFilesScanTarget {
            databases: databases.clone(),
            providers: t.providers.clone(),
        });
        project_scan_targets.push(FieldFilesScanTarget {
            databases,
            providers: t.providers,
        });
    }
    let clock = Arc::new(SharedClock(clock));
    let mut workers = assemble_field_files_scan_workers(scan_targets, clock.clone())
        .await
        .map_err(|e| {
            eprintln!("FFA_WORKER_ASSEMBLE {e:?}");
            "FIELD_FILES_WORKER_UNAVAILABLE"
        })?;
    for target in project_scan_targets {
        match assemble_native_project_files_scan(target.databases, target.providers, clock.clone())
            .await
        {
            Ok(worker) => workers.push(worker),
            Err(_) => {
                for worker in workers {
                    worker.close().await;
                }
                return Err("PROJECT_FILES_WORKER_UNAVAILABLE");
            }
        }
    }
    let result = (|| {
        let catalogue = Arc::new(current_package_catalogue().map_err(|e| {
            eprintln!("FFA_141_CATALOGUE {{e:?}}");
            "FIELD_FILES_CONFIGURATION_INVALID"
        })?);
        let mut intake = Vec::new();
        let mut uploads = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut finance_uploads = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut finance_configurations = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut journal_uploads = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut journal_configurations = Vec::new();
        let mut mounted = BTreeSet::new();
        let mut writers: BTreeMap<HoldingId, Arc<LocalFieldQuarantineWriter>> = BTreeMap::new();
        for (holding_id, (companies, root, indices)) in grouped {
            let (i, h) = config
                .holdings
                .iter()
                .enumerate()
                .find(|(_, h)| h.registration.holding_id == holding_id)
                .ok_or_else(|| {
                    eprintln!("FFA_160_HOLDING2");
                    "FIELD_FILES_CONFIGURATION_INVALID"
                })?;
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding_id.clone(),
                    (*config.policy).clone(),
                    clock.0.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?,
            );
            let readiness = Arc::new(HoldingReadiness(
                indices.into_iter().map(|i| workers[i].clone()).collect(),
            ));
            let target = FieldIntakeTarget {
                host: h.host.clone(),
                holding_slug: h.registration.slug.clone(),
                holding: holding_id,
                company: ServiceCompanyOwnership::RegisteredHolding,
                companies: Some(companies),
                authorizer,
                catalogue: catalogue.clone(),
                clock: clock.clone(),
                policy: config.field_files_policy,
                readiness,
            };
            let writer = LocalFieldQuarantineWriter::open(&root, 2)
                .map_err(|_| "FIELD_FILES_STORE_UNAVAILABLE")?;
            writers.insert(h.registration.holding_id.clone(), Arc::new(writer.clone()));
            let store = LocalSanitizationStore::open(&root, 2)
                .map_err(|_| "FIELD_FILES_STORE_UNAVAILABLE")?;
            mounted.insert((h.host.clone(), h.registration.slug.clone()));
            #[cfg(feature = "finance-field-write")]
            for (enabled, owner_uploads, owner_configurations) in [
                (
                    config
                        .finance_field_service_receipt_writes
                        .contains(&target.holding),
                    &mut finance_uploads,
                    &mut finance_configurations,
                ),
                (
                    config.finance_journal_reads.contains_key(&target.holding),
                    &mut journal_uploads,
                    &mut journal_configurations,
                ),
            ] {
                if !enabled {
                    continue;
                }
                let companies = config
                    .finance_journal_reads
                    .get(&target.holding)
                    .into_iter()
                    .flatten()
                    .filter(|company| {
                        target
                            .companies
                            .as_ref()
                            .is_some_and(|all| all.contains(*company))
                    })
                    .cloned()
                    .collect::<BTreeSet<_>>();
                if companies.is_empty() {
                    continue;
                }
                for company in &companies {
                    owner_configurations.push(
                        crate::finance_journal_create::FinanceJournalCreateConfiguration::new(
                            super::finance_composition_environment(config),
                            target.holding.clone(),
                            company.clone(),
                            catalogue.clone(),
                        )
                        .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?,
                    );
                }
                // One HTTP target per Holding; actual native Company selection
                // chooses its declared configuration rather than a first match.
                let mut owner_target = target.clone();
                owner_target.companies = Some(companies);
                owner_uploads.push(FieldUploadTarget {
                    intake: Arc::new(owner_target),
                    pool: pools[i + 1].raw().clone(),
                    writer: writer.clone(),
                    store: store.clone(),
                });
            }
            uploads.push(FieldUploadTarget {
                intake: Arc::new(target.clone()),
                pool: pools[i + 1].raw().clone(),
                writer,
                store,
            });
            intake.push(target);
        }
        let scopes = Arc::new(FieldServiceReadScopeHeaders);
        let a = field_intake_router(
            config.policy.clone(),
            config.holdings_registry.clone(),
            scopes.clone(),
            intake,
        )
        .map_err(|_| "FIELD_FILES_ROUTER_INVALID")?;
        let b = field_upload_router(
            config.policy.clone(),
            config.holdings_registry.clone(),
            scopes.clone(),
            uploads,
        )
        .map_err(|_| "FIELD_FILES_ROUTER_INVALID")?;
        let router = a.merge(b);
        #[cfg(feature = "finance-field-write")]
        let withdrawal = FinanceWithdrawalBindings {
            payment: finance_configurations.clone(),
            journal: journal_configurations.clone(),
        };
        #[cfg(not(feature = "finance-field-write"))]
        let withdrawal = FinanceWithdrawalBindings::default();
        #[cfg(feature = "finance-field-write")]
        let router = if finance_uploads.is_empty() {
            router
        } else {
            router.merge(
                crate::field_upload_http::finance_payment_upload_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    scopes.clone(),
                    finance_uploads,
                    finance_configurations,
                )
                .map_err(|_| "FIELD_FILES_ROUTER_INVALID")?,
            )
        };
        #[cfg(feature = "finance-field-write")]
        let router = if journal_uploads.is_empty() {
            router
        } else {
            router.merge(
                crate::field_upload_http::finance_field_journal_upload_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    scopes,
                    journal_uploads,
                    journal_configurations,
                    config.field_attachment_binds.clone(),
                )
                .map_err(|_| "FIELD_FILES_ROUTER_INVALID")?,
            )
        };
        Ok((router, mounted, writers, withdrawal))
    })();
    match result {
        Ok((router, mounted, writers, withdrawal)) => {
            Ok((router, workers, mounted, writers, withdrawal))
        }
        Err(error) => {
            for w in workers {
                w.close().await;
            }
            Err(error)
        }
    }
}
pub(super) async fn run_workers(
    config: DevelopmentApiConfiguration,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<(), &'static str> {
    if config.field_files_providers.is_none() {
        return Err("FIELD_FILES_WORKER_TARGET_REQUIRED");
    }
    files_boot_guard(super::isolated_files_database()?.is_some())?;
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    };
    let mut pools = Vec::new();
    for database in
        std::iter::once(&config.control).chain(config.holdings.iter().map(|h| &h.database))
    {
        match database.connect(limits).await {
            Ok(p) => pools.push(p),
            Err(_) => {
                for p in pools {
                    p.close().await;
                }
                return Err("FIELD_FILES_DATABASE_UNAVAILABLE");
            }
        }
    }
    let result = assemble(&config, &pools, Arc::new(SystemAccountClock)).await;
    match result {
        Ok((_router, workers, _mounted, _writers, _withdrawal)) => {
            let cleanup_result = (|| {
                let raw = config
                    .field_files_providers
                    .as_ref()
                    .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?;
                let targets = parse_field_files_runtime_configuration(
                    &serde_json::to_vec(raw).map_err(|e| {
                        eprintln!("FFU_P1");
                        "FIELD_FILES_CONFIGURATION_INVALID"
                    })?,
                    &config.holdings_registry,
                )
                .map_err(|e| {
                    eprintln!("FFU_P2 {e:?}");
                    "FIELD_FILES_CONFIGURATION_INVALID"
                })?;
                eprintln!("FFU_COUNTS targets={{targets.len()}} workers={{workers.len()}}");
                if targets.len() != workers.len() {
                    eprintln!("FFU_LEN_MISMATCH");
                    return Err("FIELD_FILES_CONFIGURATION_INVALID");
                }
                targets
                    .into_iter()
                    .zip(&workers)
                    .map(|(target, worker)| {
                        let scope = worker.cleanup_scope();
                        if scope.holding_id != target.holding_id
                            || scope.company_id != target.company_id
                        {
                            return Err("FIELD_FILES_CONFIGURATION_INVALID");
                        }
                        let h = config
                            .holdings
                            .iter()
                            .find(|h| h.registration.holding_id == target.holding_id)
                            .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?;
                        let root = target
                            .providers
                            .files_roots
                            .get(&h.registration.files_binding)
                            .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?;
                        let writer = LocalFieldQuarantineWriter::open(root, 2)
                            .map_err(|_| "FIELD_FILES_STORE_UNAVAILABLE")?;
                        worker
                            .cleanup_worker(writer)
                            .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")
                    })
                    .collect::<Result<Vec<_>, &'static str>>()
            })();
            let cleanup = match cleanup_result {
                Ok(value) => value,
                Err(error) => {
                    for worker in workers {
                        worker.close().await;
                    }
                    for pool in pools {
                        pool.close().await;
                    }
                    return Err(error);
                }
            };
            run_field_files_workers(workers, cleanup, shutdown).await;
            for p in pools {
                p.close().await;
            }
            Ok(())
        }
        Err(e) => {
            for p in pools {
                p.close().await;
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::files_boot_guard;

    #[test]
    fn legacy_boot_without_isolated_opt_in_is_unchanged() {
        assert_eq!(files_boot_guard(false), Ok(()));
    }

    #[test]
    fn isolated_opt_in_is_refused_before_workers() {
        assert_eq!(
            files_boot_guard(true),
            Err("ISOLATED_FILES_CUTOVER_UNAVAILABLE")
        );
    }
}
