//! Explicit Field Files assembly from registered leased development resources.
use super::*;
use crate::{
    field_attachment_intake_http::{
        FieldIntakeProviderReadiness, FieldIntakeProviderStatus, FieldIntakeTarget,
        IsolatedFieldIntakeTarget, field_intake_router, field_intake_router_isolated,
    },
    field_files_runtime_configuration::parse_field_files_runtime_configuration,
    field_upload_http::{
        FieldUploadTarget, IsolatedFieldUploadTarget, field_upload_router,
        field_upload_router_isolated,
    },
    attachment_scan_worker::{
        NativeFilesScanWorker, assemble_native_isolated_files_scan_with_pool,
        assemble_native_project_files_scan,
    },
    files_scan_worker::{
        FieldFilesScanTarget, assemble_field_files_scan_workers, run_field_files_workers,
    },
    files_system_scan::{DevelopmentFilesScanConfiguration, IsolatedFilesProof},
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
fn owner_databases(config: &DevelopmentApiConfiguration) -> Vec<&RuntimeDatabase> {
    let mut owners = vec![&config.control];
    if let Some(database) = &config.control_read {
        owners.push(database);
    }
    for holding in &config.holdings {
        owners.push(&holding.database);
        if let Some(database) = &holding.read_database {
            owners.push(database);
        }
        if let Some(database) = &holding.projection_database {
            owners.push(database);
        }
    }
    owners
}
fn files_preflight(
    isolated: Option<&IsolatedDatabaseBinding>,
    owners: &[&RuntimeDatabase],
) -> Result<Option<IsolatedDatabaseBinding>, &'static str> {
    let Some(binding) = isolated else {
        return Ok(None);
    };
    crate::runtime_database::require_trusted_files_database(Some(binding), owners)
        .map(|binding| Some(binding.clone()))
        .map_err(|error| {
            if error.code == "ISOLATED_DATABASE_NOT_DISTINCT" {
                "ISOLATED_FILES_NOT_DISTINCT"
            } else {
                "ISOLATED_FILES_IDENTITY_MISMATCH"
            }
        })
}
async fn verify_isolated_files_gate(
    binding: &IsolatedDatabaseBinding,
    owners: &[&RuntimeDatabase],
) -> Result<(), &'static str> {
    match files_preflight(Some(binding), owners)? {
        Some(_) => {}
        None => return Err("ISOLATED_FILES_IDENTITY_MISMATCH"),
    }
    crate::files_system_scan::verify_isolated_files_schema(binding, owners)
        .await
        .map_err(|_| "ISOLATED_FILES_SCHEMA_UNVERIFIED")?;
    Ok(())
}
fn proof_key(scope: &AttachmentScanScope) -> (HoldingId, CompanyId) {
    (scope.holding_id.clone(), scope.company_id.clone())
}
async fn company_authority_present(pool: &DatabasePool, company: &CompanyId) -> bool {
    let Ok(mut connection) = pool.raw().acquire().await else {
        return false;
    };
    let assigned = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM assignments WHERE company_id=$1)",
    )
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await;
    let roles = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM iam_roles WHERE company_id=$1 AND status='active')",
    )
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await;
    matches!(assigned, Ok(true)) && matches!(roles, Ok(true))
}
async fn require_isolated_local_authority(
    holding: &DatabasePool,
    files: &DatabasePool,
    company: &CompanyId,
) -> Result<(), &'static str> {
    if company_authority_present(holding, company).await
        && company_authority_present(files, company).await
    {
        Ok(())
    } else {
        Err("ISOLATED_FILES_AUTHORITY_UNAVAILABLE")
    }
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
    let isolated = super::isolated_files_database()?;
    let owners = owner_databases(config);
    if let Some(binding) = isolated.as_ref() {
        verify_isolated_files_gate(binding, &owners).await?;
    }
    if pools.len() != config.holdings.len() + 1 {
        return Err("FIELD_FILES_DATABASES_INVALID");
    }
    crate::files_system_scan::require_pool_identity(&pools[0], &config.control)
        .await
        .map_err(|_| "FIELD_FILES_DATABASE_IDENTITY_MISMATCH")?;
    for (i, holding) in config.holdings.iter().enumerate() {
        crate::files_system_scan::require_pool_identity(&pools[i + 1], &holding.database)
            .await
            .map_err(|_| "FIELD_FILES_DATABASE_IDENTITY_MISMATCH")?;
    }
    eprintln!("FFA_72_BEFORE");
    let bytes = serde_json::to_vec(raw).map_err(|e| {
        eprintln!("FFA_72_SERDE {e}");
        "FIELD_FILES_CONFIGURATION_INVALID"
    })?;
    let targets = parse_field_files_runtime_configuration(&bytes, &config.holdings_registry)
        .map_err(|e| {
            eprintln!("FFA_74_PARSE {e:?}");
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
        if h.registration.files_binding != t.files_binding {
            eprintln!("FFA_94_ROOT");
            return Err("FIELD_FILES_CONFIGURATION_INVALID");
        }
        let root = t
            .files_root_for(&t.files_binding)
            .map_err(|_| {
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
            eprintln!("FFA_112_SCANCFG {e:?}");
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
    let mut isolated_pool: Option<DatabasePool> = None;
    let mut isolated_proofs: BTreeMap<(HoldingId, CompanyId), Arc<IsolatedFilesProof>> =
        BTreeMap::new();
    let mut workers: Vec<NativeFilesScanWorker<SharedClock>> = Vec::new();
    if let Some(binding) = isolated.as_ref() {
        let pool = binding
            .connect(PoolLimits {
                max_connections: 3,
                acquire_timeout: Duration::from_secs(5),
            })
            .await
            .map_err(|_| "ISOLATED_FILES_PILOT_UNVERIFIED")?;
        crate::files_system_scan::require_pool_identity(&pool, binding.database())
            .await
            .map_err(|_| "ISOLATED_FILES_PILOT_UNVERIFIED")?;
        for target in &scan_targets {
            let scope = target.databases.scope().clone();
            let proof = crate::files_system_scan::verify_isolated_files(
                binding,
                &owners,
                &config.holdings_registry,
                &scope,
            )
            .await
            .map_err(|_| "ISOLATED_FILES_PILOT_UNVERIFIED")?;
            if isolated_proofs.contains_key(&proof_key(&scope)) {
                for worker in workers {
                    worker.close().await;
                }
                pool.close().await;
                return Err("ISOLATED_FILES_PILOT_UNVERIFIED");
            }
            match assemble_native_isolated_files_scan_with_pool(
                binding,
                proof.clone(),
                pool.clone(),
                scope.clone(),
                target.providers.clone(),
                clock.clone(),
                true,
            )
            .await
            {
                Ok(worker) => workers.push(worker),
                Err(_) => {
                    for worker in workers {
                        worker.close().await;
                    }
                    pool.close().await;
                    return Err("ISOLATED_FILES_PILOT_UNVERIFIED");
                }
            }
            isolated_proofs.insert(proof_key(&scope), Arc::new(proof));
        }
        for target in &scan_targets {
            let scope = target.databases.scope().clone();
            let proof = isolated_proofs
                .get(&proof_key(&scope))
                .map(|proof| (**proof).clone())
                .ok_or("ISOLATED_FILES_PILOT_UNVERIFIED")?;
            match assemble_native_isolated_files_scan_with_pool(
                binding,
                proof,
                pool.clone(),
                scope,
                target.providers.clone(),
                clock.clone(),
                false,
            )
            .await
            {
                Ok(worker) => workers.push(worker),
                Err(_) => {
                    for worker in workers {
                        worker.close().await;
                    }
                    pool.close().await;
                    return Err("ISOLATED_FILES_PILOT_UNVERIFIED");
                }
            }
        }
        for target in &scan_targets {
            let scope = target.databases.scope();
            let authority = match config
                .holdings
                .iter()
                .position(|h| h.registration.holding_id.as_str() == scope.holding_id.as_str())
            {
                Some(index) => {
                    require_isolated_local_authority(&pools[index + 1], &pool, &scope.company_id)
                        .await
                }
                None => Err("ISOLATED_FILES_AUTHORITY_UNAVAILABLE"),
            };
            if let Err(error) = authority {
                for worker in workers {
                    worker.close().await;
                }
                pool.close().await;
                return Err(error);
            }
        }
        isolated_pool = Some(pool);
    } else {
        workers = assemble_field_files_scan_workers(scan_targets, clock.clone())
            .await
            .map_err(|e| {
                eprintln!("FFA_WORKER_ASSEMBLE {e:?}");
                "FIELD_FILES_WORKER_UNAVAILABLE"
            })?;
        for target in project_scan_targets {
            match assemble_native_project_files_scan(
                target.databases,
                target.providers,
                clock.clone(),
            )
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
    }
    let result = (|| {
        let catalogue = Arc::new(current_package_catalogue().map_err(|e| {
            eprintln!("FFA_141_CATALOGUE {e:?}");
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
            let holding_pool = isolated_pool
                .clone()
                .unwrap_or_else(|| pools[i + 1].clone());
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    holding_pool.clone(),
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
                if enabled && isolated_pool.is_some() {
                    return Err("ISOLATED_FILES_FINANCE_UNAVAILABLE");
                }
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
                pool: holding_pool.raw().clone(),
                writer,
                store,
            });
            intake.push(target);
        }
        let scopes = Arc::new(FieldServiceReadScopeHeaders);
        let a = if let Some(binding) = isolated.as_ref() {
            let mut targets = Vec::with_capacity(intake.len());
            for target in intake {
                let companies = target
                    .companies
                    .as_ref()
                    .ok_or("FIELD_FILES_ROUTER_INVALID")?;
                if companies.is_empty() {
                    return Err("FIELD_FILES_ROUTER_INVALID");
                }
                let mut proofs = BTreeMap::new();
                for company in companies {
                    let proof = isolated_proofs
                        .get(&(target.holding.clone(), company.clone()))
                        .cloned()
                        .ok_or("FIELD_FILES_ROUTER_INVALID")?;
                    proofs.insert(company.clone(), proof);
                }
                let holding_index = config
                    .holdings
                    .iter()
                    .position(|h| h.registration.holding_id == target.holding)
                    .ok_or("FIELD_FILES_ROUTER_INVALID")?;
                targets.push(IsolatedFieldIntakeTarget {
                    target,
                    holding_pool: pools[holding_index + 1].raw().clone(),
                    binding: binding.clone(),
                    proofs,
                });
            }
            field_intake_router_isolated(
                config.policy.clone(),
                config.holdings_registry.clone(),
                scopes.clone(),
                targets,
                owners.as_slice(),
            )
        } else {
            field_intake_router(
                config.policy.clone(),
                config.holdings_registry.clone(),
                scopes.clone(),
                intake,
            )
        }
        .map_err(|_| "FIELD_FILES_ROUTER_INVALID")?;
        let b = if let Some(binding) = isolated.as_ref() {
            let mut targets = Vec::with_capacity(uploads.len());
            for upload in uploads {
                let companies = upload
                    .intake
                    .companies
                    .as_ref()
                    .ok_or("FIELD_FILES_ROUTER_INVALID")?;
                if companies.is_empty() {
                    return Err("FIELD_FILES_ROUTER_INVALID");
                }
                let mut proofs = BTreeMap::new();
                for company in companies {
                    let proof = isolated_proofs
                        .get(&(upload.intake.holding.clone(), company.clone()))
                        .cloned()
                        .ok_or("FIELD_FILES_ROUTER_INVALID")?;
                    proofs.insert(company.clone(), proof);
                }
                let holding_index = config
                    .holdings
                    .iter()
                    .position(|h| h.registration.holding_id == upload.intake.holding)
                    .ok_or("FIELD_FILES_ROUTER_INVALID")?;
                targets.push(IsolatedFieldUploadTarget {
                    upload,
                    holding_pool: pools[holding_index + 1].raw().clone(),
                    binding: binding.clone(),
                    proofs,
                });
            }
            field_upload_router_isolated(
                config.policy.clone(),
                config.holdings_registry.clone(),
                scopes.clone(),
                targets,
                owners.as_slice(),
            )
        } else {
            field_upload_router(
                config.policy.clone(),
                config.holdings_registry.clone(),
                scopes.clone(),
                uploads,
            )
        }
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
fn cleanup_worker_idx(
    targets: &[(HoldingId, CompanyId)],
    workers: &[(HoldingId, CompanyId, bool)],
) -> Result<Vec<usize>, &'static str> {
    let err = "FIELD_FILES_CONFIGURATION_INVALID";
    if targets.is_empty() || workers.len() != targets.len().checked_mul(2).ok_or(err)? {
        return Err(err);
    }
    let mut want = BTreeSet::new();
    for key in targets {
        if key.0.as_str().is_empty() || key.1.as_str().is_empty() || !want.insert(key.clone()) {
            return Err(err);
        }
    }
    let mut field = BTreeMap::new();
    let mut project = BTreeMap::new();
    for (i, (holding, company, is_field)) in workers.iter().enumerate() {
        if holding.as_str().is_empty() || company.as_str().is_empty() {
            return Err(err);
        }
        let partition = if *is_field { &mut field } else { &mut project };
        if partition
            .insert((holding.clone(), company.clone()), i)
            .is_some()
        {
            return Err(err);
        }
    }
    if field.len() != targets.len()
        || project.len() != targets.len()
        || field.keys().any(|key| !want.contains(key))
        || project.keys().any(|key| !want.contains(key))
    {
        return Err(err);
    }
    targets
        .iter()
        .map(|key| field.get(key).copied().ok_or(err))
        .collect()
}
pub(super) async fn run_workers(
    config: DevelopmentApiConfiguration,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<(), &'static str> {
    if config.field_files_providers.is_none() {
        return Err("FIELD_FILES_WORKER_TARGET_REQUIRED");
    }
    let isolated = super::isolated_files_database()?;
    if let Some(binding) = isolated.as_ref() {
        verify_isolated_files_gate(binding, &owner_databases(&config)).await?;
    }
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
            if isolated.is_some() {
                let cleanup_result = (|| {
                    let raw = config
                        .field_files_providers
                        .as_ref()
                        .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?;
                    let targets = parse_field_files_runtime_configuration(
                        &serde_json::to_vec(raw)
                            .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?,
                        &config.holdings_registry,
                    )
                    .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?;
                    let scopes = targets
                        .iter()
                        .map(|target| (target.holding_id.clone(), target.company_id.clone()))
                        .collect::<Vec<_>>();
                    let described = workers
                        .iter()
                        .map(|worker| {
                            let scope = worker.cleanup_scope();
                            (
                                scope.holding_id.clone(),
                                scope.company_id.clone(),
                                worker.is_field_only(),
                            )
                        })
                        .collect::<Vec<_>>();
                    let idx = cleanup_worker_idx(&scopes, &described)?;
                    let mut cleanup = Vec::with_capacity(idx.len());
                    for (i, &wi) in idx.iter().enumerate() {
                        cleanup.push(
                            workers
                                .get(wi)
                                .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?
                                .independent_cleanup_worker(
                                    targets
                                        .get(i)
                                        .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?,
                                )
                                .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?,
                        );
                    }
                    Ok(cleanup)
                })();
                match cleanup_result {
                    Ok(cleanup) => {
                        crate::attachment_scan_worker::run_independent_field_files_workers(
                            workers,
                            cleanup,
                            shutdown,
                        )
                        .await;
                        for p in pools {
                            p.close().await;
                        }
                        return Ok(());
                    }
                    Err(error) => {
                        for worker in workers {
                            worker.close().await;
                        }
                        for p in pools {
                            p.close().await;
                        }
                        return Err(error);
                    }
                }
            }
            let cleanup_result = (|| {
                let raw = config
                    .field_files_providers
                    .as_ref()
                    .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?;
                let targets = parse_field_files_runtime_configuration(
                    &serde_json::to_vec(raw)
                        .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?,
                    &config.holdings_registry,
                )
                .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?;
                let scopes = targets
                    .iter()
                    .map(|target| (target.holding_id.clone(), target.company_id.clone()))
                    .collect::<Vec<_>>();
                let described = workers
                    .iter()
                    .map(|worker| {
                        let scope = worker.cleanup_scope();
                        (
                            scope.holding_id.clone(),
                            scope.company_id.clone(),
                            worker.is_field_only(),
                        )
                    })
                    .collect::<Vec<_>>();
                let idx = cleanup_worker_idx(&scopes, &described)?;
                let mut cleanup = Vec::with_capacity(idx.len());
                for (i, &wi) in idx.iter().enumerate() {
                    cleanup.push(
                        workers
                            .get(wi)
                            .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?
                            .cleanup_worker(
                                targets
                                    .get(i)
                                    .ok_or("FIELD_FILES_CONFIGURATION_INVALID")?,
                            )
                            .map_err(|_| "FIELD_FILES_CONFIGURATION_INVALID")?,
                    );
                }
                Ok(cleanup)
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
    use super::verify_isolated_files_gate;
    use super::{cleanup_worker_idx, files_preflight, proof_key};
    use crate::field_attachment_intake_http::isolated_identity_matches;
    use crate::field_files_runtime_configuration::FieldFilesProviderTarget;
    use crate::attachment_scan_worker::{
        IndependentFieldFilesCleanupWorker, NativeFilesScanConfiguration,
        NativeFilesScannerConfig,
        assemble_independent_files_scan_with_proof_and_pool,
    };
    use crate::files_system_scan::{require_pool_identity, verify_isolated_files};
    use crate::runtime_database::{IsolatedDatabaseBinding, RuntimeDatabase};
    use erpx_files_server::public::attachment_scan::AttachmentScanScope;
    use erpx_files_server::public::{malware_scanner::ClamAvConfig, preview::PreviewToolConfiguration};
    use erpx_identity_access_server::public::account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry,
    };
    use erpx_identity_access_server::public::{AccountPolicy, HoldingOrigin, SystemAccountClock};
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, MigrationTrack, PoolLimits, connect_pool, load_migrations,
        migrate_database,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    use sqlx::postgres::{PgConnectOptions, PgConnection};
    use sqlx::{AssertSqlSafe, Connection, Row};
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn durable(database: &str, role: &str) -> RuntimeDatabase {
        RuntimeDatabase::Durable {
            configuration: erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                &format!("postgres://{role}:pw@127.0.0.1:5432/{database}"),
            )
            .unwrap(),
            identity: (database.to_owned(), role.to_owned()),
        }
    }
    fn exact_binding() -> IsolatedDatabaseBinding {
        IsolatedDatabaseBinding::new(
            durable("erpx_dev_files", "erpx_dev_files_app"),
            "erpx_dev_files",
            "erpx_dev_files_app",
        )
        .unwrap()
    }

    #[test]
    fn legacy_boot_without_isolated_opt_in_is_unchanged() {
        assert!(matches!(files_preflight(None, &[]), Ok(None)));
    }

    #[test]
    fn exact_distinct_binding_passes_preflight() {
        let binding = exact_binding();
        let owner = durable("erpx_dev_h001_write", "erpx_dev_h001_write_app");
        let verified = files_preflight(Some(&binding), &[&owner])
            .unwrap()
            .unwrap();
        assert_eq!(
            verified.expected_identity(),
            &("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned())
        );
    }

    #[test]
    fn binding_colliding_with_owner_database_is_refused_before_schema_check() {
        let binding = exact_binding();
        assert_eq!(
            files_preflight(Some(&binding), &[binding.database()]),
            Err("ISOLATED_FILES_NOT_DISTINCT")
        );
    }

    fn scope(holding: &str, company: &str) -> (HoldingId, CompanyId) {
        (
            HoldingId::new(holding).unwrap(),
            CompanyId::new(company).unwrap(),
        )
    }
    fn worker(scope: &(HoldingId, CompanyId), field: bool) -> (HoldingId, CompanyId, bool) {
        (scope.0.clone(), scope.1.clone(), field)
    }

    #[test]
    fn cleanup_idx_matches_both_partitions_per_tenant_out_of_order() {
        let a = scope("h001", "c001");
        let b = scope("h001", "c002");
        let c = scope("h002", "c001");
        let targets = vec![a.clone(), b.clone(), c.clone()];
        let workers = vec![
            worker(&c, false),
            worker(&b, true),
            worker(&a, false),
            worker(&c, true),
            worker(&b, false),
            worker(&a, true),
        ];
        assert_eq!(cleanup_worker_idx(&targets, &workers), Ok(vec![5, 1, 3]));
    }

    #[test]
    fn cleanup_idx_rejects_malformed_and_mismatched_scopes() {
        let err: Result<Vec<usize>, &'static str> = Err("FIELD_FILES_CONFIGURATION_INVALID");
        let a = scope("h001", "c001");
        let b = scope("h002", "c001");
        let x = scope("h003", "c001");
        let targets = vec![a.clone(), b.clone()];
        assert_eq!(cleanup_worker_idx(&[], &[]), err);
        assert_eq!(
            cleanup_worker_idx(&targets, &[worker(&a, true), worker(&b, true)]),
            err
        );
        assert_eq!(
            cleanup_worker_idx(
                &[a.clone(), a.clone()],
                &[
                    worker(&a, true),
                    worker(&a, false),
                    worker(&b, true),
                    worker(&b, false),
                ]
            ),
            err
        );
        assert_eq!(
            cleanup_worker_idx(
                &targets,
                &[
                    worker(&a, true),
                    worker(&b, true),
                    worker(&a, false),
                    worker(&a, false),
                ]
            ),
            err
        );
        assert_eq!(
            cleanup_worker_idx(
                &targets,
                &[
                    worker(&a, true),
                    worker(&b, true),
                    worker(&a, false),
                    worker(&x, false),
                ]
            ),
            err
        );
    }

    #[test]
    fn proof_key_distinguishes_holding_and_company() {
        type Scope = erpx_files_server::public::attachment_scan::AttachmentScanScope;
        let a = Scope {
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("c001").unwrap(),
        };
        let b = Scope {
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("c002").unwrap(),
        };
        let c = Scope {
            holding_id: HoldingId::new("h002").unwrap(),
            company_id: CompanyId::new("c001").unwrap(),
        };
        assert_ne!(proof_key(&a), proof_key(&b));
        assert_ne!(proof_key(&a), proof_key(&c));
        assert_eq!(proof_key(&a), proof_key(&a));
    }

    const FDB: &str = "erpx_dev_files";
    const FROLE: &str = "erpx_dev_files_app";
    const MIG: &str = "erpx_probe_migration";
    const ADM: &str = "erpx_probe_admin";
    const WDB: &str = "erpx_dev_files_wrong";
    const FB: &str = "HOLDING_H001_FILES";

    fn opts(socket: &Path, port: u16, user: &str, db: &str) -> PgConnectOptions {
        PgConnectOptions::new()
            .socket(socket)
            .port(port)
            .username(user)
            .database(db)
    }
    fn sdb(socket: &Path, port: u16, user: &str, db: &str, idb: &str, irole: &str) -> RuntimeDatabase {
        RuntimeDatabase::Durable {
            configuration: DatabaseConfig::from_options(opts(socket, port, user, db)).unwrap(),
            identity: (idb.to_owned(), irole.to_owned()),
        }
    }
    fn reg() -> ConfiguredHoldingRegistry {
        let policy = AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        };
        ConfiguredHoldingRegistry::new(
            &policy,
            vec![ConfiguredAccountHolding {
                holding_id: HoldingId::new("h001").unwrap(),
                slug: "acme".into(),
                write_binding: "HOLDING_H001_DB".into(),
                read_binding: "HOLDING_H001_READ_DB".into(),
                files_binding: FB.into(),
            }],
        )
        .unwrap()
    }
    fn ascope(holding: &str, company: &str) -> AttachmentScanScope {
        AttachmentScanScope {
            holding_id: HoldingId::new(holding).unwrap(),
            company_id: CompanyId::new(company).unwrap(),
        }
    }
    fn tgt(holding: &str, company: &str, binding: &str, root: &Path, tmp: &Path) -> FieldFilesProviderTarget {
        let mut roots = BTreeMap::new();
        roots.insert(binding.to_owned(), root.to_path_buf());
        FieldFilesProviderTarget {
            holding_id: HoldingId::new(holding).unwrap(),
            company_id: CompanyId::new(company).unwrap(),
            files_binding: binding.to_owned(),
            files_root: root.to_path_buf(),
            providers: NativeFilesScanConfiguration {
                files_roots: roots,
                temporary_root: tmp.to_path_buf(),
                preview_binary: PathBuf::from("/usr/bin/true"),
                preview_tools: PreviewToolConfiguration::new(
                    Path::new("/usr/bin/true"),
                    Path::new("/usr/bin/true"),
                )
                .unwrap(),
                scanner: NativeFilesScannerConfig::Clamd(ClamAvConfig {
                    socket: tmp.join("clamd.sock"),
                    database_directory: tmp.join("clamdb"),
                    maximum_definition_age: Duration::from_secs(86400),
                    command_timeout: Duration::from_secs(1),
                    scan_timeout: Duration::from_secs(5),
                    concurrent_scans: 1,
                }),
            },
        }
    }
    async fn cnt(pool: &DatabasePool, table: &str) -> i64 {
        sqlx::query_scalar::<_, i64>(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(pool.raw())
            .await
            .expect("count query")
    }
    fn pport() -> u16 {
        let raw = std::env::var("ERPX_PRODUCT_PROBE_PORT")
            .expect("ERPX_PRODUCT_PROBE_PORT required for isolated Files pilot lease");
        let port: u16 = raw.parse().expect("ERPX_PRODUCT_PROBE_PORT invalid");
        assert_ne!(port, 0, "ERPX_PRODUCT_PROBE_PORT must not be zero");
        assert!(
            !matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
                && !(3200..=3299).contains(&port),
            "ERPX_PRODUCT_PROBE_PORT {port} is reserved or shared"
        );
        port
    }
    fn psock(port: u16) -> PathBuf {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let raw = PathBuf::from(
            std::env::var("ERPX_PRODUCT_PROBE_SOCKET")
                .expect("ERPX_PRODUCT_PROBE_SOCKET required for isolated Files pilot lease"),
        );
        assert!(raw.is_absolute(), "pilot socket directory must be absolute");
        let link = std::fs::symlink_metadata(&raw).expect("pilot socket directory must exist");
        assert!(
            link.is_dir() && !link.file_type().is_symlink(),
            "pilot socket directory must not be a symlink"
        );
        let socket = std::fs::canonicalize(&raw).expect("pilot socket directory must canonicalize");
        let tmp = std::fs::canonicalize("/tmp").expect("/tmp must canonicalize");
        let temp = std::fs::canonicalize(std::env::temp_dir()).expect("temp must canonicalize");
        assert_ne!(socket, tmp, "pilot socket must not be the shared /tmp directory");
        assert_ne!(socket, temp, "pilot socket must not be the shared temp directory");
        assert!(
            socket.parent() == Some(tmp.as_path()) || socket.parent() == Some(temp.as_path()),
            "pilot socket directory must be a private folder directly under /tmp or temp"
        );
        let dir = std::fs::metadata(&socket).unwrap();
        assert_eq!(dir.mode() & 0o077, 0, "pilot socket directory must be owner-only");
        let sp = socket.join(format!(".s.PGSQL.{port}"));
        let sl = std::fs::symlink_metadata(&sp).expect("pilot socket file must exist");
        assert!(!sl.file_type().is_symlink(), "pilot socket file must not be a symlink");
        let sf = std::fs::metadata(&sp).unwrap();
        assert!(sf.file_type().is_socket(), "pilot socket file must be a socket");
        assert_eq!(dir.uid(), sf.uid(), "pilot socket must be owned by its directory owner");
        socket
    }
    async fn drp(admin: &mut PgConnection, name: &str, lease: &str) {
        let row = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text AS owner,shobj_description(oid,'pg_database') AS lease FROM pg_database WHERE datname=$1",
        )
        .bind(name)
        .fetch_one(&mut *admin)
        .await
        .expect("owned database lookup");
        assert_eq!(row.get::<String, _>("owner"), MIG, "pilot database owner mismatch");
        assert_eq!(
            row.try_get::<Option<String>, _>("lease")
                .expect("lease comment")
                .as_deref(),
            Some(lease),
            "pilot database lease mismatch"
        );
        sqlx::query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname=$1 AND pid<>pg_backend_pid()")
            .bind(name)
            .fetch_all(&mut *admin)
            .await
            .expect("terminate pilot backends");
        let mut tries = 0;
        loop {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut *admin)
                .await
            {
                Ok(_) => break,
                Err(e) if e.as_database_error().and_then(|x| x.code()).as_deref() == Some("55006") && tries < 29 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Err(e) => panic!("pilot database drop failed: {e:?}"),
            }
        }
    }

    #[tokio::test]
    #[ignore = "requires disposable socket-only PG18 lease: ERPX_PRODUCT_PROBE_SOCKET and ERPX_PRODUCT_PROBE_PORT, roles erpx_probe_admin (superuser) and erpx_probe_migration (LOGIN CREATEDB, no createrole/bypassrls), pg_hba local trust for erpx_probe_admin/erpx_probe_migration/erpx_dev_files_app and reject otherwise, fresh cluster without erpx_dev_files database or erpx_dev_files_app role"]
    async fn isolated_files_pilot_disposable_postgres() {
        let port = pport();
        let socket = psock(port);
        let limits = PoolLimits {
            max_connections: 2,
            acquire_timeout: Duration::from_secs(5),
        };
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let lease = format!("erpx-files-pilot:{}{nanos}", std::process::id());
        let mut admin = PgConnection::connect_with(&opts(&socket, port, ADM, "postgres"))
            .await
            .expect("pilot admin unavailable");
        let cl = sqlx::query(
            "SELECT version() AS version,current_setting('server_version_num')::int AS num,current_setting('listen_addresses') AS listen,current_setting('unix_socket_directories') AS dirs,current_setting('port') AS shown_port,pg_is_in_recovery() AS recovery",
        )
        .fetch_one(&mut admin)
        .await
        .expect("pilot cluster identity unavailable");
        assert!(
            cl.get::<String, _>("version").starts_with("PostgreSQL 18."),
            "pilot cluster must be PostgreSQL 18"
        );
        let num: i32 = cl.get("num");
        assert!((180000..190000).contains(&num), "pilot cluster is not PostgreSQL 18");
        assert_eq!(cl.get::<String, _>("listen"), "", "pilot cluster must not listen on TCP");
        assert_eq!(
            cl.get::<String, _>("dirs"),
            socket.to_str().expect("pilot socket utf8"),
            "pilot cluster socket directory mismatch"
        );
        let shown: String = cl.get("shown_port");
        assert_eq!(shown.parse::<u16>().expect("shown port"), port, "pilot cluster port mismatch");
        assert!(!cl.get::<bool, _>("recovery"), "pilot cluster must not be in recovery");
        let mig = sqlx::query(
            "SELECT rolcanlogin,rolsuper,rolcreatedb,rolcreaterole,rolbypassrls FROM pg_roles WHERE rolname=$1",
        )
        .bind(MIG)
        .fetch_one(&mut admin)
        .await
        .expect("pilot migration role must exist");
        assert!(mig.get::<bool, _>("rolcanlogin"), "pilot migration role must login");
        assert!(!mig.get::<bool, _>("rolsuper"), "pilot migration role must not be superuser");
        assert!(mig.get::<bool, _>("rolcreatedb"), "pilot migration role must create databases");
        assert!(!mig.get::<bool, _>("rolcreaterole"), "pilot migration role must not create roles");
        assert!(!mig.get::<bool, _>("rolbypassrls"), "pilot migration role must not bypass RLS");
        let roles: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_roles WHERE rolname=$1")
            .bind(FROLE)
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(roles, 0, "pilot lease must start without the files app role");
        let dbs: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_database WHERE datname=ANY($1)")
            .bind(vec![FDB, WDB])
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(dbs, 0, "pilot lease must start without pilot databases");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE ROLE {FROLE} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS"
        )))
        .execute(&mut admin)
        .await
        .expect("create pilot app role");
        for r in ["erpx_probe_app", "erpx_probe_jobs"] {
            sqlx::raw_sql(AssertSqlSafe(format!(
                "CREATE ROLE {r} NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS"
            )))
            .execute(&mut admin)
            .await
            .expect("create pilot runtime role");
        }
        for name in [FDB, WDB] {
            sqlx::raw_sql(AssertSqlSafe(format!(
                "CREATE DATABASE \"{name}\" OWNER {MIG} TEMPLATE template0"
            )))
            .execute(&mut admin)
            .await
            .expect("create pilot database");
            sqlx::raw_sql(AssertSqlSafe(format!(
                "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; GRANT CONNECT,TEMPORARY ON DATABASE \"{name}\" TO {FROLE}; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
            )))
            .execute(&mut admin)
            .await
            .expect("grant pilot database");
        }
        let mpool = connect_pool(
            &DatabaseConfig::from_options(opts(&socket, port, MIG, FDB)).unwrap(),
            limits,
        )
        .await
        .expect("pilot migration pool unavailable");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "ALTER DEFAULT PRIVILEGES FOR ROLE {MIG} IN SCHEMA public GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO {FROLE}; ALTER DEFAULT PRIVILEGES FOR ROLE {MIG} IN SCHEMA public GRANT USAGE,SELECT ON SEQUENCES TO {FROLE}; GRANT USAGE ON SCHEMA public TO {FROLE}"
        )))
        .execute(mpool.raw())
        .await
        .expect("pilot default privileges");
        let files = load_migrations(
            Path::new("/nonexistent/erpx-migration-root-absent"),
            MigrationTrack::HoldingWrite,
        )
        .await
        .expect("holding migrations must load");
        migrate_database(&mpool, MigrationTrack::HoldingWrite, &files)
            .await
            .expect("pilot holding migration failed");
        sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('c001','company','c001','Pilot Co','c001')")
            .execute(mpool.raw())
            .await
            .expect("seed pilot company");
        let owners = [
            sdb(&socket, port, MIG, "erpx_probe_control", "erpx_probe_control", MIG),
            sdb(&socket, port, MIG, "erpx_probe_holding", "erpx_probe_holding", MIG),
        ];
        let own: Vec<&RuntimeDatabase> = owners.iter().collect();
        let binding = IsolatedDatabaseBinding::new(
            sdb(&socket, port, FROLE, FDB, FDB, FROLE),
            FDB,
            FROLE,
        )
        .expect("pilot binding must construct");
        let pool = match binding.connect(limits).await {
            Ok(p) => p,
            Err(_) => panic!("pilot binding connect failed"),
        };
        let idr = sqlx::query(
            "SELECT current_database()::text AS db,current_user::text AS role,session_user::text AS srole",
        )
        .fetch_one(pool.raw())
        .await
        .expect("pilot identity query failed");
        assert_eq!(idr.get::<String, _>("db"), FDB, "connected database mismatch");
        assert_eq!(idr.get::<String, _>("role"), FROLE, "connected role mismatch");
        assert_eq!(idr.get::<String, _>("srole"), FROLE, "connected session role mismatch");
        assert!(
            require_pool_identity(&pool, binding.database()).await.is_ok(),
            "pilot pool identity must verify"
        );
        let verified = files_preflight(Some(&binding), &own).expect("pilot preflight");
        assert!(verified.is_some(), "pilot preflight must return the binding");
        assert_eq!(
            verify_isolated_files_gate(&binding, &own).await,
            Ok(()),
            "pilot isolated gate must pass"
        );
        let reg = reg();
        let sc = ascope("h001", "c001");
        let proof = match verify_isolated_files(&binding, &own, &reg, &sc).await {
            Ok(p) => p,
            Err(_) => panic!("pilot proof verification failed"),
        };
        assert_eq!(proof.database(), FDB);
        assert_eq!(proof.role(), FROLE);
        assert_eq!(proof.holding_id().as_str(), "h001");
        assert_eq!(proof.company_id().as_str(), "c001");
        assert_eq!(proof.files_binding(), FB);
        assert_eq!(proof.schema_sha256().len(), 64);
        assert!(
            proof.schema_sha256().bytes().all(|b| b.is_ascii_hexdigit()),
            "pilot schema digest must be hex"
        );
        assert!(
            proof.require_matches(&binding, &sc, FB).is_ok(),
            "pilot proof must match its scope"
        );
        assert!(
            isolated_identity_matches(proof.database(), proof.role(), FDB, FROLE),
            "upload identity predicate must match the live session"
        );
        for t in ["attachments", "attachment_scan_attempts", "upload_intents", "field_file_scan_cursor"] {
            assert_eq!(cnt(&pool, t).await, 0, "pilot baseline {t} must be empty");
        }
        assert_eq!(cnt(&pool, "organization_nodes").await, 1, "pilot seed company count");
        assert!(
            verify_isolated_files(&binding, &own, &reg, &ascope("h999", "c001"))
                .await
                .is_err(),
            "wrong holding tenant must be rejected"
        );
        assert!(proof.require_matches(&binding, &ascope("h002", "c001"), FB).is_err(), "wrong holding proof must be rejected");
        assert!(proof.require_matches(&binding, &ascope("h001", "c999"), FB).is_err(), "wrong company proof must be rejected");
        assert!(proof.require_matches(&binding, &sc, "HOLDING_H002_FILES").is_err(), "wrong files binding proof must be rejected");
        assert!(
            IsolatedDatabaseBinding::new(sdb(&socket, port, FROLE, WDB, WDB, FROLE), FDB, FROLE).is_err(),
            "wrong database binding must be rejected"
        );
        let wpool = connect_pool(
            &DatabaseConfig::from_options(opts(&socket, port, FROLE, WDB)).unwrap(),
            limits,
        )
        .await
        .expect("wrong database pool unavailable");
        assert!(
            require_pool_identity(&wpool, binding.database()).await.is_err(),
            "wrong database pool identity must be rejected"
        );
        let wt: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_tables WHERE schemaname='public'")
            .fetch_one(wpool.raw())
            .await
            .unwrap();
        assert_eq!(wt, 0, "wrong database must have no tables");
        let bad = IsolatedDatabaseBinding::new(sdb(&socket, port, MIG, FDB, FDB, FROLE), FDB, FROLE)
            .expect("wrong role binding constructs at config time");
        assert!(bad.connect(limits).await.is_err(), "wrong connected role must be rejected");
        let clock = Arc::new(SystemAccountClock);
        assert!(
            assemble_independent_files_scan_with_proof_and_pool(
                &binding,
                proof.clone(),
                pool.clone(),
                ascope("h001", "c999"),
                clock.clone(),
                true,
            )
            .await
            .is_err(),
            "wrong company scan assembly must be rejected"
        );
        assert!(
            assemble_independent_files_scan_with_proof_and_pool(
                &binding,
                proof.clone(),
                pool.clone(),
                ascope("h002", "c001"),
                clock.clone(),
                true,
            )
            .await
            .is_err(),
            "wrong holding scan assembly must be rejected"
        );
        for t in ["attachments", "attachment_scan_attempts", "upload_intents", "field_file_scan_cursor"] {
            assert_eq!(cnt(&pool, t).await, 0, "rejections must write zero rows to {t}");
        }
        let tx = match assemble_independent_files_scan_with_proof_and_pool(
            &binding,
            proof.clone(),
            pool.clone(),
            sc.clone(),
            clock.clone(),
            true,
        )
        .await
        {
            Ok(v) => v,
            Err(_) => panic!("scan assembly with verified proof failed"),
        };
        assert_eq!(tx.scope().holding_id.as_str(), "h001");
        assert_eq!(tx.scope().company_id.as_str(), "c001");
        assert_eq!(tx.files_binding(), Some(FB));
        match tx.proof() {
            Some(p) => {
                assert_eq!(p.database(), FDB);
                assert_eq!(p.role(), FROLE);
                assert_eq!(p.files_binding(), FB);
                assert_eq!(p.schema_sha256(), proof.schema_sha256());
            }
            None => panic!("scan transactions must carry the verified proof"),
        }
        let mut tc = tx.pool().raw().acquire().await.expect("scan pool acquire");
        let tdb: String = sqlx::query_scalar("SELECT current_database()::text")
            .fetch_one(&mut *tc)
            .await
            .expect("scan pool database query");
        assert_eq!(tdb, FDB, "scan transactions must run on the verified database");
        drop(tc);
        match tx.next_field_candidate().await {
            Ok(None) => {}
            _ => panic!("scan candidate on empty pilot database must be none"),
        }
        assert_eq!(cnt(&pool, "field_file_scan_cursor").await, 1, "scan cursor after candidate check");
        assert_eq!(cnt(&pool, "attachments").await, 0, "scan check must not create attachments");
        let hnow: i64 = i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("http867 clock")
                .as_millis(),
        )
        .expect("http867 millis");
        let hauth = hnow - 60_000;
        let hwire = format!("{}p1o", "pilot867".repeat(5));
        assert_eq!(hwire.len(), 43, "http867 session wire must be base64url43");
        sqlx::raw_sql(AssertSqlSafe(
            "CREATE TABLE holding_bindings (holding_id TEXT PRIMARY KEY, slug TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, write_binding TEXT NOT NULL UNIQUE, read_binding TEXT NOT NULL UNIQUE, files_binding TEXT NOT NULL UNIQUE, status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','suspended'))); \
             CREATE TABLE \"user\" (id TEXT PRIMARY KEY, name TEXT NOT NULL, email TEXT NOT NULL UNIQUE, \"emailVerified\" BIGINT NOT NULL DEFAULT 0, image TEXT, \"createdAt\" BIGINT NOT NULL, \"updatedAt\" BIGINT NOT NULL); \
             CREATE TABLE session (id TEXT PRIMARY KEY, \"expiresAt\" TEXT NOT NULL, token TEXT NOT NULL UNIQUE, \"createdAt\" TEXT NOT NULL, \"updatedAt\" TEXT NOT NULL, \"ipAddress\" TEXT, \"userAgent\" TEXT, \"userId\" TEXT NOT NULL); \
             CREATE TABLE principals (id TEXT PRIMARY KEY, user_id TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','suspended')), created_at BIGINT NOT NULL); \
             CREATE TABLE account_device_browsers (id text PRIMARY KEY, active_session_id text, revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0), pending_nonce text, pending_until bigint, updated_at bigint NOT NULL); \
             CREATE TABLE account_device_accounts (session_id text PRIMARY KEY, browser_id text NOT NULL REFERENCES account_device_browsers(id) ON DELETE CASCADE, handle text NOT NULL UNIQUE); \
             CREATE TABLE native_account_device_group_keys (cookie_digest text PRIMARY KEY CHECK(cookie_digest ~ '^[0-9a-f]{64}$'), browser_id text NOT NULL REFERENCES account_device_browsers(id) ON DELETE CASCADE CHECK(browser_id ~ '^[0-9a-f]{64}$'), created_at bigint NOT NULL, revoked_at bigint); \
             CREATE TABLE sso_session_bindings (session_id text PRIMARY KEY, audience text NOT NULL, environment text NOT NULL CHECK(environment='development'), parent_session_id text, authenticated_at bigint NOT NULL, absolute_expires_at bigint NOT NULL CHECK(absolute_expires_at>authenticated_at), CHECK(absolute_expires_at<=authenticated_at+43200000))"
                .to_owned(),
        ))
        .execute(mpool.raw())
        .await
        .expect("http867 control tables");
        sqlx::query("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h001','acme','Pilot Holding','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active')")
            .execute(mpool.raw())
            .await
            .expect("http867 holding binding seed");
        sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",image,\"createdAt\",\"updatedAt\") VALUES('user','Pilot User','pilot-http867@example.test',1,NULL,$1,$1)")
            .bind(hnow)
            .execute(mpool.raw())
            .await
            .expect("http867 user seed");
        sqlx::query(r#"INSERT INTO session(id,"expiresAt",token,"createdAt","updatedAt","userId") VALUES('parent-session',to_char(to_timestamp($1::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),'parent-token-http867',to_char(to_timestamp($2::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),to_char(to_timestamp($2::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),'user')"#)
            .bind(hnow + 7_200_000)
            .bind(hauth)
            .execute(mpool.raw())
            .await
            .expect("http867 parent session seed");
        sqlx::query(r#"INSERT INTO session(id,"expiresAt",token,"createdAt","updatedAt","userId") VALUES('child-session',to_char(to_timestamp($1::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),translate(rtrim(encode(sha256(convert_to($3,'UTF8')),'base64'),'='),'+/','-_'),to_char(to_timestamp($2::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),to_char(to_timestamp($2::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),'user')"#)
            .bind(hnow + 3_600_000)
            .bind(hauth)
            .bind(&hwire)
            .execute(mpool.raw())
            .await
            .expect("http867 child session seed");
        sqlx::query("INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES('parent-session','account','development',NULL,$1,$2),('child-session','holding:development:h001:acme.example.test','development','parent-session',$1,$3)")
            .bind(hauth)
            .bind(hauth + 43_200_000)
            .bind(hauth + 21_600_000)
            .execute(mpool.raw())
            .await
            .expect("http867 sso bindings seed");
        sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('br1','branch','north','North','c001','c001','br1','active'),('dep1','department','engineering','Engineering','br1','c001','br1','active')")
            .execute(mpool.raw())
            .await
            .expect("http867 workspace nodes seed");
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('c001','pilot_role','Pilot Role',true,1,'active')")
            .execute(mpool.raw())
            .await
            .expect("http867 role seed");
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('c001','pilot_role',1,'[\"records.read\",\"records.write\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0)")
            .execute(mpool.raw())
            .await
            .expect("http867 role revision seed");
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) VALUES('grant','user','pilot_role','[\"field_service\"]','c001','br1',$1,$2,NULL,3,'holding',NULL)")
            .bind(hnow - 1_000)
            .bind(hnow + 3_600_000)
            .execute(mpool.raw())
            .await
            .expect("http867 assignment seed");
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES('child-session','user','c001','grant',3,7,$1,$2)")
            .bind(hnow + 3_600_000)
            .bind(hnow)
            .execute(mpool.raw())
            .await
            .expect("http867 work context seed");
        sqlx::query("INSERT INTO finance_parties(id,company_id,kind,code,name,currency,tax_registration,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at,person_id) VALUES('customer-1','c001','customer','CUST867','Pilot Customer','USD',NULL,30,0,'active',1,$1,$1,NULL)")
            .bind(hnow)
            .execute(mpool.raw())
            .await
            .expect("http867 customer seed");
        sqlx::query("INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES('wh867','c001','br1','WH867','Pilot Warehouse','active',1)")
            .execute(mpool.raw())
            .await
            .expect("http867 warehouse seed");
        sqlx::query("INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) VALUES('order-867','c001','br1','dep1','sales','ORD-867','customer-1','wh867','USD','2026-01-01','2026-01-02','','draft',0,0,NULL,1,'user',NULL,$1,$1)")
            .bind(hnow)
            .execute(mpool.raw())
            .await
            .expect("http867 commerce order seed");
        sqlx::query("INSERT INTO support_tickets(id,company_id,branch_id,department_id,order_id,customer_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES('ticket-867','c001','br1','dep1','order-867','customer-1','Pilot ticket','Pilot issue','user','2026-01-02','open',1,'user',$1,$1)")
            .bind(hnow)
            .execute(mpool.raw())
            .await
            .expect("http867 ticket seed");
        {
            let mut atx = mpool.raw().begin().await.expect("http867 agreement tx");
            sqlx::raw_sql(AssertSqlSafe(format!(
                "INSERT INTO field_service_agreements(id,company_id,branch_id,department_id,customer_id,asset_id,title,start_date,end_date,currency,visit_rate_minor,status,created_by,reviewed_by,reviewed_at,version,created_at,updated_at) VALUES('agreement-867','c001','br1','dep1','customer-1',NULL,'Pilot agreement','2026-01-01','2026-12-31','USD',0,'active','user','reviewer-867',{hnow},2,{hnow},{hnow}); \
                 INSERT INTO field_service_agreement_events(id,agreement_id,version,action,actor_id,reason,status,created_at) VALUES('agreement-867-create','agreement-867',1,'create','user','Pilot agreement draft','draft',{hnow}),('agreement-867-activate','agreement-867',2,'activate','reviewer-867','Pilot independent review','active',{hnow})"
            )))
            .execute(&mut *atx)
            .await
            .expect("http867 agreement seed");
            atx.commit().await.expect("http867 agreement commit");
        }
        sqlx::query("INSERT INTO field_service_orders(id,company_id,branch_id,department_id,ticket_id,ticket_version,agreement_id,agreement_version,asset_id,issue,site,technician_id,scheduled_at,status,version,created_by,created_at,updated_at) VALUES('visit-867','c001','br1','dep1','ticket-867',1,'agreement-867',2,NULL,'Pilot issue','Pilot site','user',NULL,'open',1,'user',$1,$1)")
            .bind(hnow)
            .execute(mpool.raw())
            .await
            .expect("http867 visit seed");
        {
            let mut gtx = mpool.raw().begin().await.expect("http867 grant tx");
            sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('c001','service',1,'active',0,NULL,1,'pilot867','pilot867',$1)")
                .bind(hnow)
                .execute(&mut *gtx)
                .await
                .expect("http867 package grant seed");
            sqlx::query(r#"INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES('grant-867-event','c001','service','user','pilot867',NULL,'{"companyId":"c001","packageId":"service","packageVersion":1,"state":"active","startsAt":0,"endsAt":null,"version":1,"reason":"pilot867","evidence":"pilot867"}',$1)"#)
                .bind(hnow)
                .execute(&mut *gtx)
                .await
                .expect("http867 package grant event seed");
            gtx.commit().await.expect("http867 grant commit");
        }
        let hroot = std::env::temp_dir().join(format!("eh867-{}-{}", std::process::id(), nanos % 1_000_000));
        let hfroot = hroot.join("files");
        let htroot = hroot.join("tmp");
        std::fs::create_dir_all(htroot.join("clamdb")).expect("http867 clamdb dir");
        std::fs::create_dir_all(&hfroot).expect("http867 files root");
        std::fs::write(htroot.join("clamdb/daily.cvd"), b"pilot867").expect("http867 clamdb definitions");
        std::fs::write(
            htroot.join("preview-stub.sh"),
            r#"#!/bin/sh
d=${1%/*}
printf 'RIFF\022\000\000\000WEBPVP8L\005\000\000\000/\000\000\000\000\000' > "$d/preview.webp"
c=$(/usr/bin/shasum -a 256 "$d/preview.webp")
c=${c%% *}
r=$(/bin/cat "$2" | /usr/bin/sed 's/.*"checksum_sha256":"\([0-9a-f]*\)".*/\1/')
printf '{"kind":"rendered","source_checksum_sha256":"%s","checksum_sha256":"%s","media":"webp","width":1,"height":1,"libvips":"8.19.0"}' "$r" "$c"
"#,
        )
        .expect("http867 preview stub write");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                htroot.join("preview-stub.sh"),
                std::fs::Permissions::from_mode(0o700),
            )
            .expect("http867 preview stub mode");
        }
        {
            use std::os::unix::fs::PermissionsExt;
            for d in [&hroot, &hfroot, &htroot] {
                std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)).expect("http867 root mode");
            }
        }
        let hsock = htroot.join("clamd.sock");
        let hlistener = tokio::net::UnixListener::bind(&hsock).expect("http867 clamd stub bind");
        let hstub = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = hlistener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut cmd: Vec<u8> = Vec::new();
                    let mut one = [0u8; 1];
                    loop {
                        match stream.read(&mut one).await {
                            Ok(0) | Err(_) => return,
                            Ok(_) => {
                                if one[0] == 0 {
                                    break;
                                }
                                cmd.push(one[0]);
                                if cmd.len() > 64 {
                                    return;
                                }
                            }
                        }
                    }
                    let text = String::from_utf8_lossy(&cmd).into_owned();
                    if text == "zINSTREAM" {
                        loop {
                            let mut lenb = [0u8; 4];
                            if stream.read_exact(&mut lenb).await.is_err() {
                                return;
                            }
                            let n = u32::from_be_bytes(lenb) as usize;
                            if n == 0 {
                                break;
                            }
                            let mut buf = vec![0u8; n];
                            if stream.read_exact(&mut buf).await.is_err() {
                                return;
                            }
                        }
                        let _ = stream.write_all(b"stream: OK\0").await;
                    } else if text == "zVERSION" {
                        let _ = stream.write_all(b"ClamAV 0.0.0-pilot867/1/Thu Jan  1 00:00:00 2026\0").await;
                    } else {
                        let _ = stream.write_all(b"PONG\0").await;
                    }
                });
            }
        });
        let hpolicy: Arc<AccountPolicy> = Arc::new(AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        });
        let hregistry: Arc<ConfiguredHoldingRegistry> = Arc::new(
            ConfiguredHoldingRegistry::new(
                &hpolicy,
                vec![ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".into(),
                    write_binding: "HOLDING_H001_DB".into(),
                    read_binding: "HOLDING_H001_READ_DB".into(),
                    files_binding: FB.into(),
                }],
            )
            .unwrap(),
        );
        let hclock_dyn: Arc<dyn erpx_platform_shared_server::public::Clock + Send + Sync> =
            Arc::new(SystemAccountClock);
        let hclock = Arc::new(super::super::SharedClock(hclock_dyn.clone()));
        let hauthorizer = Arc::new(
            erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer::new(
                pool.clone(),
                pool.clone(),
                HoldingId::new("h001").unwrap(),
                (*hpolicy).clone(),
                hclock_dyn,
                hregistry.clone(),
            )
            .expect("http867 authorizer"),
        );
        let hcatalogue = Arc::new(
            erpx_commercial_server::public::purchases::current_package_catalogue()
                .expect("http867 catalogue"),
        );
        let mut hproviders = tgt("h001", "c001", FB, &hfroot, &htroot).providers;
        hproviders.preview_binary = htroot.join("preview-stub.sh");
        let hworker = crate::attachment_scan_worker::assemble_native_isolated_files_scan_with_pool(
            &binding,
            proof.clone(),
            pool.clone(),
            sc.clone(),
            hproviders,
            hclock.clone(),
            true,
        )
        .await
        .expect("http867 scan worker assembly");
        let hwriter = erpx_files_server::public::field_visit_upload::LocalFieldQuarantineWriter::open(&hfroot, 2)
            .expect("http867 quarantine writer");
        let hstore = erpx_files_server::public::attachment_scan::LocalSanitizationStore::open(&hfroot, 2)
            .expect("http867 sanitization store");
        let hproofs: BTreeMap<CompanyId, Arc<crate::files_system_scan::IsolatedFilesProof>> = BTreeMap::from([(
            CompanyId::new("c001").unwrap(),
            Arc::new(proof.clone()),
        )]);
        let hmk = |companies: std::collections::BTreeSet<CompanyId>| {
            crate::field_attachment_intake_http::FieldIntakeTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                holding: HoldingId::new("h001").unwrap(),
                company: crate::service_company_ownership::ServiceCompanyOwnership::RegisteredHolding,
                companies: Some(companies),
                authorizer: hauthorizer.clone(),
                catalogue: hcatalogue.clone(),
                clock: hclock.clone(),
                policy: crate::field_attachment_intake_http::FieldIntakePolicy {
                    mode: crate::field_attachment_intake_http::FieldIntakeMode::Enabled,
                    uploads_frozen: false,
                },
                readiness: Arc::new(super::HoldingReadiness(vec![hworker.clone()])),
            }
        };
        let hscopes: Arc<dyn crate::http_scope::BusinessScopeSlugs> =
            Arc::new(crate::field_service_reservation_read_http::FieldServiceReadScopeHeaders);
        let hc001 = CompanyId::new("c001").unwrap();
        let hc999 = CompanyId::new("c999").unwrap();
        for t in ["attachment_sets", "attachments", "attachment_links", "upload_intents"] {
            assert_eq!(cnt(&pool, t).await, 0, "http867 baseline {t} must be empty");
        }
        assert_eq!(
            crate::field_attachment_intake_http::field_intake_router_isolated(
                hpolicy.clone(),
                hregistry.clone(),
                hscopes.clone(),
                vec![crate::field_attachment_intake_http::IsolatedFieldIntakeTarget {
                    target: hmk(std::collections::BTreeSet::from([hc001.clone(), hc999.clone()])),
                    holding_pool: pool.raw().clone(),
                    binding: binding.clone(),
                    proofs: hproofs.clone(),
                }],
                &own,
            )
            .unwrap_err()
            .code,
            "ISOLATED_FILES_PILOT_UNAVAILABLE",
            "unmounted company scope must fail intake router construction"
        );
        assert_eq!(
            crate::field_upload_http::field_upload_router_isolated(
                hpolicy.clone(),
                hregistry.clone(),
                hscopes.clone(),
                vec![crate::field_upload_http::IsolatedFieldUploadTarget {
                    upload: crate::field_upload_http::FieldUploadTarget {
                        intake: Arc::new(hmk(std::collections::BTreeSet::from([hc001.clone(), hc999.clone()]))),
                        pool: pool.raw().clone(),
                        writer: hwriter.clone(),
                        store: hstore.clone(),
                    },
                    holding_pool: pool.raw().clone(),
                    binding: binding.clone(),
                    proofs: hproofs.clone(),
                }],
                &own,
            )
            .unwrap_err()
            .code,
            "FIELD_UPLOAD_RUNTIME_UNAVAILABLE",
            "unmounted company scope must fail upload router construction"
        );
        assert!(
            crate::field_attachment_intake_http::field_intake_router(
                hpolicy.clone(),
                hregistry.clone(),
                hscopes.clone(),
                vec![hmk(std::collections::BTreeSet::from([hc001.clone(), hc999.clone()]))],
            )
            .is_ok(),
            "legacy unisolated intake mount must remain available for companies rejected by the scoped mount"
        );
        assert!(
            crate::field_upload_http::field_upload_router(
                hpolicy.clone(),
                hregistry.clone(),
                hscopes.clone(),
                vec![crate::field_upload_http::FieldUploadTarget {
                    intake: Arc::new(hmk(std::collections::BTreeSet::from([hc001.clone(), hc999.clone()]))),
                    pool: pool.raw().clone(),
                    writer: hwriter.clone(),
                    store: hstore.clone(),
                }],
            )
            .is_ok(),
            "legacy unisolated upload mount must remain available for companies rejected by the scoped mount"
        );
        assert!(
            matches!(files_preflight(None, &[]), Ok(None)),
            "legacy unisolated preflight must remain available alongside scoped rejection"
        );
        for t in ["attachment_sets", "attachments", "attachment_links", "upload_intents"] {
            assert_eq!(cnt(&pool, t).await, 0, "construction rejections must write zero rows to {t}");
        }
        let wdb_owner = sdb(&socket, port, FROLE, FDB, FDB, FROLE);
        let wrole_owner = sdb(&socket, port, FROLE, "erpx_probe_holding", "erpx_probe_holding", FROLE);
        for bad_owners in [vec![&wdb_owner], vec![&wrole_owner]] {
            assert_eq!(
                crate::field_attachment_intake_http::field_intake_router_isolated(
                    hpolicy.clone(),
                    hregistry.clone(),
                    hscopes.clone(),
                    vec![crate::field_attachment_intake_http::IsolatedFieldIntakeTarget {
                        target: hmk(std::collections::BTreeSet::from([hc001.clone()])),
                        holding_pool: pool.raw().clone(),
                        binding: binding.clone(),
                        proofs: hproofs.clone(),
                    }],
                    &bad_owners,
                )
                .unwrap_err()
                .code,
                "ISOLATED_FILES_PILOT_UNAVAILABLE",
                "wrong database/role owner must fail intake router construction"
            );
            assert_eq!(
                crate::field_upload_http::field_upload_router_isolated(
                    hpolicy.clone(),
                    hregistry.clone(),
                    hscopes.clone(),
                    vec![crate::field_upload_http::IsolatedFieldUploadTarget {
                        upload: crate::field_upload_http::FieldUploadTarget {
                            intake: Arc::new(hmk(std::collections::BTreeSet::from([hc001.clone()]))),
                            pool: pool.raw().clone(),
                            writer: hwriter.clone(),
                            store: hstore.clone(),
                        },
                        holding_pool: pool.raw().clone(),
                        binding: binding.clone(),
                        proofs: hproofs.clone(),
                    }],
                    &bad_owners,
                )
                .unwrap_err()
                .code,
                "FIELD_UPLOAD_RUNTIME_UNAVAILABLE",
                "wrong database/role owner must fail upload router construction"
            );
        }
        for t in ["attachment_sets", "attachments", "attachment_links", "upload_intents"] {
            assert_eq!(cnt(&pool, t).await, 0, "wrong database/role mount denial must write zero rows to {t}");
        }
        let wtn: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_tables WHERE schemaname='public'")
            .fetch_one(wpool.raw())
            .await
            .unwrap();
        assert_eq!(wtn, 0, "wrong database must write zero tables");
        let htarget = hmk(std::collections::BTreeSet::from([hc001.clone()]));
        let hintake = crate::field_attachment_intake_http::field_intake_router_isolated(
            hpolicy.clone(),
            hregistry.clone(),
            hscopes.clone(),
            vec![crate::field_attachment_intake_http::IsolatedFieldIntakeTarget {
                target: htarget.clone(),
                holding_pool: pool.raw().clone(),
                binding: binding.clone(),
                proofs: hproofs.clone(),
            }],
            &own,
        )
        .expect("http867 intake router");
        let hupload = crate::field_upload_http::field_upload_router_isolated(
            hpolicy.clone(),
            hregistry.clone(),
            hscopes.clone(),
            vec![crate::field_upload_http::IsolatedFieldUploadTarget {
                upload: crate::field_upload_http::FieldUploadTarget {
                    intake: Arc::new(htarget.clone()),
                    pool: pool.raw().clone(),
                    writer: hwriter.clone(),
                    store: hstore.clone(),
                },
                holding_pool: pool.raw().clone(),
                binding: binding.clone(),
                proofs: hproofs.clone(),
            }],
            &own,
        )
        .expect("http867 upload router");
        let hservice = Arc::new(crate::files::FilesService::new(
            hauthorizer.clone(),
            crate::files::FilesConfiguration::new(
                HoldingId::new("h001").unwrap(),
                "acme".to_owned(),
                hc001.clone(),
            ),
            hclock.clone(),
        ));
        let howners: Arc<dyn crate::files::WithdrawalOwners> =
            Arc::new(crate::field_upload_http::WithdrawalOwnerBindings {
                holding: HoldingId::new("h001").unwrap(),
                legacy_generic: false,
                generic_companies: std::collections::BTreeSet::new(),
                field: BTreeMap::from([(
                    hc001.clone(),
                    crate::field_service_reservation_read::FieldServiceReservationReadConfiguration::new(
                        crate::field_service_parts::FieldServicePartsEnvironment::Development,
                        HoldingId::new("h001").unwrap(),
                        hc001.clone(),
                        hcatalogue.clone(),
                    )
                    .expect("http867 field read configuration")
                    .with_attachments(false),
                )]),
                payment: BTreeMap::new(),
                journal: BTreeMap::new(),
                policy: crate::field_attachment_intake_http::FieldIntakePolicy {
                    mode: crate::field_attachment_intake_http::FieldIntakeMode::Enabled,
                    uploads_frozen: false,
                },
                clock: hclock.clone(),
            });
        let hbackend = crate::files::FilesBackend::new(hpolicy.clone(), hscopes.clone(), hservice)
            .with_withdrawal_owners(howners);
        let hwithdraw = erpx_files_server::public::attachment_http::attachment_withdraw_router(vec![
            erpx_files_server::public::attachment_http::AttachmentReadHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(hbackend),
            },
        ])
        .expect("http867 withdraw router");
        let hrouter = hintake.merge(hupload).merge(hwithdraw);
        macro_rules! hsend {
            ($req:expr) => {{
                let response = tower::ServiceExt::oneshot(hrouter.clone(), $req)
                    .await
                    .expect("http867 router response");
                let status = response.status();
                let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
                    .await
                    .expect("http867 response body");
                (status, String::from_utf8_lossy(&bytes).into_owned())
            }};
        }
        let hcookie = format!("__Host-erpx-product={hwire}");
        let hbase = |host: &'static str, company: &'static str| {
            axum::http::Request::builder()
                .header("host", host)
                .header("origin", "https://acme.example.test")
                .header("cookie", hcookie.as_str())
                .header("x-erpx-context-company", company)
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment", "grant")
                .header("x-erpx-context-assignment-version", "3")
        };
        let hcreate_body = r#"{"targetType":"field_service_visit","targetId":"visit-867","componentKind":"record","purposeKey":"site_photo","expectedTargetVersion":1}"#;
        let (status, body) = hsend!(
            hbase("northstar.example.test", "c001")
                .method("POST")
                .uri("/api/v1/holdings/acme/field-service/attachment-sets")
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-intake-create-1")
                .body(axum::body::Body::from(hcreate_body))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "unmounted host intake must 404: {body}");
        assert!(body.contains("NOT_FOUND"), "unmounted host intake code: {body}");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("POST")
                .uri("/api/v1/holdings/northstar/field-service/attachment-sets")
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-intake-create-1")
                .body(axum::body::Body::from(hcreate_body))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "wrong holding slug intake must 404: {body}");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c999")
                .method("POST")
                .uri("/api/v1/holdings/acme/field-service/attachment-sets")
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-intake-create-1")
                .body(axum::body::Body::from(hcreate_body))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE, "wrong tenant intake must 503: {body}");
        assert!(body.contains("ISOLATED_FILES_PILOT_UNAVAILABLE"), "wrong tenant intake code: {body}");
        for t in ["attachment_sets", "attachments", "attachment_links", "upload_intents"] {
            assert_eq!(cnt(&pool, t).await, 0, "negative intake must write zero rows to {t}");
        }
        let htampered = format!("x{}", &hwire[1..]);
        assert_eq!(htampered.len(), 43, "http867 tampered wire must be base64url43");
        let (status, body) = hsend!(
            axum::http::Request::builder()
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("x-erpx-context-company", "c001")
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment", "grant")
                .header("x-erpx-context-assignment-version", "3")
                .method("POST")
                .uri("/api/v1/holdings/acme/field-service/attachment-sets")
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-intake-nocookie-1")
                .body(axum::body::Body::from(hcreate_body))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED, "no-cookie intake create must 401: {body}");
        assert!(body.contains("UNAUTHENTICATED"), "no-cookie intake create code: {body}");
        let (status, body) = hsend!(
            axum::http::Request::builder()
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("cookie", format!("__Host-erpx-product={htampered}"))
                .header("x-erpx-context-company", "c001")
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment", "grant")
                .header("x-erpx-context-assignment-version", "3")
                .method("POST")
                .uri("/api/v1/holdings/acme/field-service/attachment-sets")
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-intake-tampered-1")
                .body(axum::body::Body::from(hcreate_body))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED, "tampered-wire intake create must 401: {body}");
        assert!(body.contains("UNAUTHENTICATED"), "tampered-wire intake create code: {body}");
        for t in ["attachment_sets", "attachments", "attachment_links", "upload_intents"] {
            assert_eq!(cnt(&pool, t).await, 0, "unauthenticated intake must write zero rows to {t}");
        }
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("POST")
                .uri("/api/v1/holdings/acme/field-service/attachment-sets")
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-intake-create-1")
                .body(axum::body::Body::from(hcreate_body))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::CREATED, "intake create must 201: {body}");
        let hset_value: serde_json::Value = serde_json::from_str(&body).expect("intake create json");
        let hset = hset_value["data"]["id"].as_str().expect("intake set id").to_owned();
        assert_eq!(cnt(&pool, "attachment_sets").await, 1, "intake create must persist one set");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("GET")
                .uri("/api/v1/holdings/acme/field-service/attachment-sets?targetType=field_service_visit&targetId=visit-867")
                .body(axum::body::Body::empty())
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::OK, "intake list must 200: {body}");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("POST")
                .uri("/api/v1/holdings/acme/field-service/attachment-sets/missing-set-867/files")
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-reserve-missing-1")
                .body(axum::body::Body::from(r#"{"filename":"missing.png","mediaType":"image/png","bytes":20}"#))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "reserve on missing set must 404: {body}");
        assert!(body.contains("ATTACHMENT_SET_NOT_FOUND"), "reserve on missing set code: {body}");
        assert_eq!(cnt(&pool, "upload_intents").await, 0, "missing-set reserve must write no intent");
        let mut hbytes1 = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        hbytes1.extend_from_slice(&[0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]);
        assert_eq!(hbytes1.len(), 20, "http867 png file1 must match its 20 byte reserve");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("POST")
                .uri(format!("/api/v1/holdings/acme/field-service/attachment-sets/{hset}/files"))
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-reserve-file-1")
                .body(axum::body::Body::from(r#"{"filename":"site-one.png","mediaType":"image/png","bytes":20}"#))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::CREATED, "reserve file1 must 201: {body}");
        let hreserve1: serde_json::Value = serde_json::from_str(&body).expect("reserve1 json");
        let hintent1 = hreserve1["data"]["uploadIntentId"].as_str().expect("intent1 id").to_owned();
        let hlink1 = hreserve1["data"]["attachmentLinkId"].as_str().expect("link1 id").to_owned();
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("PUT")
                .uri(format!("/api/v1/holdings/acme/field-service/uploads/{hintent1}/content"))
                .header("content-type", "image/png")
                .body(axum::body::Body::from(hbytes1.clone()))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::ACCEPTED, "upload file1 must 202: {body}");
        assert_eq!(cnt(&pool, "attachments").await, 1, "upload file1 must persist one attachment");
        assert_eq!(cnt(&pool, "attachment_links").await, 1, "upload file1 must persist one link");
        assert_eq!(cnt(&pool, "upload_intents").await, 1, "upload file1 must persist one intent");
        let mut hbytes2 = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        hbytes2.extend_from_slice(&[b'q', b'q', b'q', b'q']);
        hbytes2.extend_from_slice(&[0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]);
        assert_eq!(hbytes2.len(), 24, "http867 png file2 must match its 24 byte reserve");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("POST")
                .uri(format!("/api/v1/holdings/acme/field-service/attachment-sets/{hset}/files"))
                .header("content-type", "application/json")
                .header("idempotency-key", "http867-reserve-file-2")
                .body(axum::body::Body::from(r#"{"filename":"site-two.png","mediaType":"image/png","bytes":24}"#))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::CREATED, "reserve file2 must 201: {body}");
        let hreserve2: serde_json::Value = serde_json::from_str(&body).expect("reserve2 json");
        let hintent2 = hreserve2["data"]["uploadIntentId"].as_str().expect("intent2 id").to_owned();
        let hlink2 = hreserve2["data"]["attachmentLinkId"].as_str().expect("link2 id").to_owned();
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("PUT")
                .uri(format!("/api/v1/holdings/acme/field-service/uploads/{hintent2}/content"))
                .header("content-type", "image/png")
                .body(axum::body::Body::from(hbytes2.clone()))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::ACCEPTED, "upload file2 must 202: {body}");
        assert_eq!(cnt(&pool, "attachments").await, 2, "upload file2 must persist two attachments");
        assert_eq!(cnt(&pool, "attachment_links").await, 2, "upload file2 must persist two links");
        assert_eq!(cnt(&pool, "upload_intents").await, 2, "upload file2 must persist two intents");
        let hsrc1: String = sqlx::query_scalar("SELECT id FROM attachments WHERE upload_id=$1")
            .bind(&hintent1)
            .fetch_one(pool.raw())
            .await
            .expect("http867 source1 query");
        let hsrc2: String = sqlx::query_scalar("SELECT id FROM attachments WHERE upload_id=$1")
            .bind(&hintent2)
            .fetch_one(pool.raw())
            .await
            .expect("http867 source2 query");
        assert_ne!(hsrc1, hsrc2, "http867 sources must differ");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c999")
                .method("POST")
                .uri(format!("/api/v1/holdings/acme/attachment-links/{hlink1}/withdraw"))
                .header("content-type", "application/json")
                .header("x-erpx-api-transport", "public")
                .header("x-erpx-withdraw-rendered", "1")
                .header("idempotency-key", "http867-withdraw-wrong-1")
                .body(axum::body::Body::from(r#"{"reason":"pilot867 review withdrawal"}"#))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "wrong tenant withdraw must 404: {body}");
        assert!(body.contains("WORKSPACE_NOT_FOUND"), "wrong tenant withdraw code: {body}");
        let hstate: String = sqlx::query_scalar("SELECT state FROM attachment_links WHERE id=$1")
            .bind(&hlink1)
            .fetch_one(pool.raw())
            .await
            .expect("http867 link1 state query");
        assert_ne!(hstate, "withdrawn", "wrong tenant withdraw must not withdraw link1");
        let hw_events: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE link_id=$1 AND action='link.withdrawn'")
            .bind(&hlink1)
            .fetch_one(pool.raw())
            .await
            .expect("http867 wrong tenant withdraw event query");
        assert_eq!(hw_events, 0, "wrong tenant withdraw must write no withdraw event");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("POST")
                .uri(format!("/api/v1/holdings/acme/attachment-links/{hlink1}/withdraw"))
                .header("content-type", "application/json")
                .header("x-erpx-api-transport", "public")
                .header("x-erpx-withdraw-rendered", "1")
                .header("idempotency-key", "http867-withdraw-link-1")
                .body(axum::body::Body::from(r#"{"reason":"pilot867 review withdrawal"}"#))
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::OK, "withdraw link1 must 200: {body}");
        let hstate: String = sqlx::query_scalar("SELECT state FROM attachment_links WHERE id=$1")
            .bind(&hlink1)
            .fetch_one(pool.raw())
            .await
            .expect("http867 link1 withdrawn state query");
        assert_eq!(hstate, "withdrawn", "withdrawn link1 state");
        let h_events: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE link_id=$1 AND action='link.withdrawn'")
            .bind(&hlink1)
            .fetch_one(pool.raw())
            .await
            .expect("http867 withdraw event query");
        assert_eq!(h_events, 1, "withdraw link1 must write exactly one withdraw event");
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("GET")
                .uri(format!("/api/v1/holdings/acme/field-service/attachment-links/{hlink2}/status"))
                .body(axum::body::Body::empty())
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::OK, "status link2 must 200: {body}");
        assert!(body.contains(&hlink2), "status link2 body link id: {body}");
        assert_eq!(cnt(&pool, "attachment_sets").await, 1, "http867 contract sets");
        assert_eq!(cnt(&pool, "attachments").await, 2, "http867 contract attachments");
        assert_eq!(cnt(&pool, "attachment_links").await, 2, "http867 contract links");
        assert_eq!(cnt(&pool, "upload_intents").await, 2, "http867 contract intents");
        assert_eq!(cnt(&pool, "field_file_scan_cursor").await, 1, "http867 contract scan cursor");
        let hsrc1_id = match erpx_platform_shared_server::public::RecordId::new(hsrc1.as_str()) {
            Ok(v) => v,
            Err(_) => panic!("http867 source1 record id"),
        };
        let hsrc2_id = match erpx_platform_shared_server::public::RecordId::new(hsrc2.as_str()) {
            Ok(v) => v,
            Err(_) => panic!("http867 source2 record id"),
        };
        match hworker.run_next(Some(&hsrc1_id)).await {
            Ok(
                erpx_files_server::public::attachment_scan::AttachmentScanRunOutcome::Settled(
                    erpx_files_server::public::attachment_scan::AttachmentScanSettlement::Available,
                ),
            ) => {}
            _ => panic!("http867 scan worker must settle source1 available"),
        }
        match hworker.run_next(Some(&hsrc2_id)).await {
            Ok(
                erpx_files_server::public::attachment_scan::AttachmentScanRunOutcome::Settled(
                    erpx_files_server::public::attachment_scan::AttachmentScanSettlement::Available,
                ),
            ) => {}
            _ => panic!("http867 scan worker must settle source2 available"),
        }
        for hsrc in [&hsrc1, &hsrc2] {
            let state: (String, String, String, String) = sqlx::query_as("SELECT a.source_state,u.status,j.state,j.result_code FROM attachments a JOIN upload_intents u ON u.id=a.upload_id JOIN attachment_scan_attempts j ON j.attachment_id=a.id AND j.attempt=1 WHERE a.id=$1")
                .bind(hsrc.as_str())
                .fetch_one(pool.raw())
                .await
                .expect("http867 settled state query");
            assert_eq!(
                state,
                ("available".to_owned(), "ready".to_owned(), "clean".to_owned(), "OK".to_owned()),
                "http867 scan settlement must be durable on the verified database"
            );
            let ev: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE attachment_id=$1 AND action='scan.available'")
                .bind(hsrc.as_str())
                .fetch_one(pool.raw())
                .await
                .expect("http867 settlement event query");
            assert_eq!(ev, 1, "http867 settlement must record exactly one scan.available event per source");
        }
        let (status, body) = hsend!(
            hbase("acme.example.test", "c001")
                .method("GET")
                .uri(format!("/api/v1/holdings/acme/field-service/attachment-links/{hlink2}/status"))
                .body(axum::body::Body::empty())
                .unwrap()
        );
        assert_eq!(status, axum::http::StatusCode::OK, "settled status link2 must 200: {body}");
        assert!(body.contains(&hlink2), "settled status link2 body link id: {body}");
        assert!(body.contains("\"sourceState\":\"available\""), "settled status link2 must report available: {body}");
        drop(hmk);
        drop(hrouter);
        hstub.abort();
        let _ = std::fs::remove_file(&hsock);


        let tok = format!("{}{nanos}", std::process::id());
        let root = std::env::temp_dir().join(format!("erpx-files-pilot-{tok}"));
        let froot = root.join("files");
        let troot = root.join("tmp");
        std::fs::create_dir_all(&froot).expect("pilot files root");
        std::fs::create_dir_all(&troot).expect("pilot temp root");
        {
            use std::os::unix::fs::PermissionsExt;
            for d in [&root, &froot, &troot] {
                std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)).expect("pilot root mode");
            }
        }
        let good = tgt("h001", "c001", FB, &froot, &troot);
        let mut worker = match IndependentFieldFilesCleanupWorker::bound(tx.clone(), &good, clock.clone()) {
            Ok(v) => v,
            Err(_) => panic!("cleanup bound with verified proof failed"),
        };
        assert!(IndependentFieldFilesCleanupWorker::bound(tx.clone(), &tgt("h001", "c999", FB, &froot, &troot), clock.clone()).is_err(), "wrong company cleanup bound must be rejected");
        assert!(IndependentFieldFilesCleanupWorker::bound(tx.clone(), &tgt("h002", "c001", FB, &froot, &troot), clock.clone()).is_err(), "wrong holding cleanup bound must be rejected");
        assert!(IndependentFieldFilesCleanupWorker::bound(tx.clone(), &tgt("h001", "c001", "HOLDING_H999_FILES", &froot, &troot), clock.clone()).is_err(), "wrong binding cleanup bound must be rejected");
        use erpx_files_server::public::attachment_scan::{
            AttachmentScanEvidence, AttachmentScanSettlement, AttachmentScanTransactions,
        };
        use erpx_platform_shared_server::public::Clock as _;
        use sha2::{Digest, Sha256};
        let now = clock.now().get();
        let due = now + 3_600_000;
        let body: &[u8] = b"pilot867,scan\n";
        let sha = hex::encode(Sha256::digest(body));
        let key = "quarantine/pilot867-scan/original";
        let up = "pilot867-upload-scan";
        let src = "attachment-pilot867-upload-scan";
        sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,quarantine_key,status,created_by,expires_at,created_at,updated_at,company_id,detected_media_type)VALUES($1,'field_service_visit','pilot867-visit-scan','receipt','pilot867-scan.csv','text/csv',$2,$2,$3,$4,$4,$4,'uploaded','pilot867-actor',$5,$6,$6,'c001','text/csv')")
            .bind(up)
            .bind(body.len() as i64)
            .bind(&sha)
            .bind(key)
            .bind(due)
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan upload insert");
        sqlx::query("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,source_state,detected_media_type)VALUES($1,$2,'field_service_visit','pilot867-visit-scan','receipt',$3,1,'pilot867-scan.csv','text/csv',$4,$5,'pilot867-actor',$6,'c001','quarantined','text/csv')")
            .bind(src)
            .bind(up)
            .bind(key)
            .bind(body.len() as i64)
            .bind(&sha)
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan source insert");
        sqlx::query("INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)VALUES('pilot867-set-scan','c001','field_service_visit','pilot867-visit-scan','record','receipt',1,1,'confidential','{}','draft','pilot867-actor',$1,$1)")
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan set insert");
        sqlx::query("INSERT INTO attachment_links(id,set_id,attachment_id,upload_intent_id,state,created_by,created_at,expires_at)VALUES('pilot867-link-scan','pilot867-set-scan',$1,$2,'draft','pilot867-actor',$3,$4)")
            .bind(src)
            .bind(up)
            .bind(now)
            .bind(due)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan link insert");
        sqlx::query("UPDATE upload_intents SET attachment_set_id='pilot867-set-scan',attachment_link_id='pilot867-link-scan' WHERE id=$1")
            .bind(up)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan upload linkage update");
        sqlx::query("INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at)VALUES('pilot867-ledger-scan','c001',$1,'original',$2,$3,'stored',$4)")
            .bind(src)
            .bind(key)
            .bind(body.len() as i64)
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan ledger insert");
        let det = format!(
            r#"{{"checksum":"{sha}","bytes":{},"detectedMediaType":"text/csv"}}"#,
            body.len()
        );
        sqlx::query("INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at)VALUES('pilot867-event-scan','c001',$1,'pilot867-link-scan','pilot867-set-scan','pilot867-actor','file.quarantined',$2,$3)")
            .bind(src)
            .bind(&det)
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan event insert");
        sqlx::query("INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at)VALUES('pilot867-scan-attempt',$1,1,'pending',$2)")
            .bind(src)
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 scan attempt insert");
        let owned: bool = sqlx::query_scalar("SELECT erpx_files_field_attachment_owned($1)")
            .bind(src)
            .fetch_one(pool.raw())
            .await
            .expect("pilot867 ownership query");
        assert!(owned, "pilot867 scan source must be field-owned on the verified database");
        match tx.next_field_candidate().await {
            Ok(Some(candidate)) => assert!(
                candidate.as_str() == src,
                "pilot867 field candidate must be the seeded source after http867 settlement"
            ),
            _ => panic!("pilot867 field candidate must be the seeded source"),
        }
        let prepared = match tx.claim_and_prepare(Some(src)).await {
            Ok(Some(prepared)) => prepared,
            _ => panic!("pilot867 field scan claim must prepare the seeded source"),
        };
        let settled = tx
            .retain_current(
                prepared,
                AttachmentScanEvidence::Clean {
                    engine: "pilot867-disposable-postgres".to_owned(),
                    definition_updated_at: 1,
                    preview: None,
                },
            )
            .await;
        assert!(
            matches!(settled, Ok(AttachmentScanSettlement::Available)),
            "pilot867 scan settlement must settle available on the verified database"
        );
        let state: (String, String, String, String) = sqlx::query_as("SELECT a.source_state,u.status,j.state,j.result_code FROM attachments a JOIN upload_intents u ON u.id=a.upload_id JOIN attachment_scan_attempts j ON j.attachment_id=a.id AND j.attempt=1 WHERE a.id=$1")
            .bind(src)
            .fetch_one(pool.raw())
            .await
            .expect("pilot867 settled state query");
        assert_eq!(
            state,
            ("available".to_owned(), "ready".to_owned(), "clean".to_owned(), "OK".to_owned()),
            "pilot867 scan settlement must be durable on the verified database"
        );
        let ev: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE attachment_id=$1 AND action='scan.available'")
            .bind(src)
            .fetch_one(pool.raw())
            .await
            .expect("pilot867 settlement event query");
        assert_eq!(ev, 1, "pilot867 settlement must record exactly one scan.available event");
        match tx.next_field_candidate().await {
            Ok(None) => {}
            _ => panic!("pilot867 remaining field candidate must be none after seeded settlement"),
        }
        let cb: &[u8] = b"pilot867,cleanup\n";
        let cs = hex::encode(Sha256::digest(cb));
        let ck = "quarantine/pilot867-cleanup/original";
        let past = now - 1;
        sqlx::query("INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)VALUES('pilot867-set-cleanup','c001','field_service_visit','pilot867-visit-cleanup','record','site_photo',1,1,'confidential','{}','draft','pilot867-actor',$1,$1)")
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 cleanup set insert");
        sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,quarantine_key,status,created_by,expires_at,created_at,updated_at,company_id,detected_media_type)VALUES('pilot867-upload-cleanup','field_service_visit','pilot867-visit-cleanup','site_photo','pilot867-cleanup.csv','text/csv',$1,$1,$2,$3,$3,$3,'pending','pilot867-actor',$4,$5,$5,'c001','text/csv')")
            .bind(cb.len() as i64)
            .bind(&cs)
            .bind(ck)
            .bind(past)
            .bind(now)
            .execute(pool.raw())
            .await
            .expect("pilot867 cleanup upload insert");
        sqlx::query("INSERT INTO attachment_links(id,set_id,attachment_id,upload_intent_id,state,created_by,created_at,expires_at)VALUES('pilot867-link-cleanup','pilot867-set-cleanup',NULL,'pilot867-upload-cleanup','draft','pilot867-actor',$1,$2)")
            .bind(now)
            .bind(past)
            .execute(pool.raw())
            .await
            .expect("pilot867 cleanup link insert");
        sqlx::query("UPDATE upload_intents SET attachment_set_id='pilot867-set-cleanup',attachment_link_id='pilot867-link-cleanup' WHERE id='pilot867-upload-cleanup'")
            .execute(pool.raw())
            .await
            .expect("pilot867 cleanup upload linkage update");
        match worker.run_once().await {
            Ok(()) => {}
            Err(_) => panic!("cleanup run_once with dedicated expired pilot draft failed"),
        }
        drop(worker);
        let cstate: (String, String, String) = sqlx::query_as("SELECT s.state,l.state,u.status FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id JOIN upload_intents u ON u.attachment_link_id=l.id WHERE s.id='pilot867-set-cleanup'")
            .fetch_one(pool.raw())
            .await
            .expect("pilot867 cleanup state query");
        assert_eq!(
            cstate,
            ("expired".to_owned(), "expired".to_owned(), "expired".to_owned()),
            "pilot867 cleanup must expire the draft set, link and intent on the verified database"
        );
        let cev: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM attachment_events WHERE set_id='pilot867-set-cleanup' AND action='link.expired'),(SELECT count(*) FROM attachment_events WHERE set_id='pilot867-set-cleanup' AND action='set.expired')")
            .fetch_one(pool.raw())
            .await
            .expect("pilot867 cleanup event query");
        assert_eq!(cev, (1, 1), "pilot867 cleanup must record one link.expired and one set.expired event");
        let claims: i64 = sqlx::query_scalar("SELECT count(*) FROM field_upload_object_cleanup_claims WHERE company_id='c001' AND object_key=$1")
            .bind(ck)
            .fetch_one(pool.raw())
            .await
            .expect("pilot867 cleanup claim query");
        assert_eq!(claims, 0, "pilot867 cleanup claim must be cleared after reconcile");
        assert!(
            froot.join(hex::encode(Sha256::digest(ck.as_bytes()))).is_dir(),
            "pilot867 cleanup reconcile must have taken the physical object lock under the files root"
        );
        let keep: (String, String) = sqlx::query_as("SELECT s.state,l.state FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id WHERE s.id='pilot867-set-scan'")
            .fetch_one(pool.raw())
            .await
            .expect("pilot867 scan lineage after cleanup query");
        assert_eq!(keep, ("draft".to_owned(), "draft".to_owned()), "pilot867 cleanup must leave the settled scan lineage untouched");
        assert_eq!(cnt(&pool, "attachment_sets").await, 3, "combined http867 and pilot867 rows must persist three sets");
        assert_eq!(cnt(&pool, "attachments").await, 3, "cleanup must not create attachments beyond the http867 and pilot867 scan sources");
        assert_eq!(cnt(&pool, "attachment_links").await, 4, "combined http867 and pilot867 rows must persist four links");
        assert_eq!(cnt(&pool, "upload_intents").await, 4, "cleanup must expire only the pilot867 cleanup intent among four intents");
        assert_eq!(cnt(&pool, "field_file_scan_cursor").await, 1, "combined scan cursor must remain one row");
        hworker.close().await;
        tx.close().await;
        pool.close().await;
        wpool.close().await;
        mpool.close().await;
        drp(&mut admin, FDB, &lease).await;
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{FDB}\" OWNER {MIG} TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .expect("recreate empty pilot database");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{FDB}\" FROM PUBLIC; GRANT CONNECT,TEMPORARY ON DATABASE \"{FDB}\" TO {FROLE}; COMMENT ON DATABASE \"{FDB}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .expect("grant recreated pilot database");
        assert!(
            files_preflight(Some(&binding), &own).is_ok(),
            "empty pilot database still passes config preflight"
        );
        assert_eq!(
            verify_isolated_files_gate(&binding, &own).await,
            Err("ISOLATED_FILES_SCHEMA_UNVERIFIED"),
            "unmigrated pilot database must fail the schema gate"
        );
        assert!(
            verify_isolated_files(&binding, &own, &reg, &sc).await.is_err(),
            "unmigrated pilot database must not produce a proof"
        );
        let mut ec = PgConnection::connect_with(&opts(&socket, port, ADM, FDB))
            .await
            .expect("empty pilot database admin connect");
        let et: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_tables WHERE schemaname='public'")
            .fetch_one(&mut ec)
            .await
            .unwrap();
        assert_eq!(et, 0, "schema rejection must leave zero tables");
        drop(ec);
        drp(&mut admin, FDB, &lease).await;
        drp(&mut admin, WDB, &lease).await;
        sqlx::query("DROP ROLE erpx_dev_files_app")
            .execute(&mut admin)
            .await
            .expect("drop pilot app role");
        sqlx::query("DROP ROLE erpx_probe_jobs")
            .execute(&mut admin)
            .await
            .expect("drop pilot jobs role");
        sqlx::query("DROP ROLE erpx_probe_app")
            .execute(&mut admin)
            .await
            .expect("drop pilot runtime role");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&hroot);
    }
}
