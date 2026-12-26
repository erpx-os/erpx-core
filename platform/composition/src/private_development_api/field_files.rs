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
    files_scan_native::{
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
                        crate::files_scan_native::run_independent_field_files_workers(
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
    use super::{cleanup_worker_idx, files_preflight, proof_key};
    use crate::runtime_database::{IsolatedDatabaseBinding, RuntimeDatabase};
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};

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
}
