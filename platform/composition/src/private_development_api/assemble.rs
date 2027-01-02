use super::*;

pub(super) fn build_platform_targets(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    control_read: Option<&DatabasePool>,
    holding_files: &Vec<MigrationFile>,
    clock: &Arc<dyn Clock + Send + Sync>,
    platform_administration_targets: &mut Vec<erpx_platform_administration_server::public::platform_operations::PlatformHttpTarget>,
    platform_projection_targets: &mut Vec<erpx_platform_administration_server::public::platform_operations_projection::PlatformOperationsProjectionHttpTarget>,
    platform_executive_targets: &mut Vec<erpx_platform_administration_server::public::platform_executive::PlatformExecutiveHttpTarget>,
    platform_iam_targets: &mut Vec<erpx_identity_access_server::public::iam_roles_http::IamPlatformRolesReviewsHttpTarget>,
    platform_assignment_targets: &mut Vec<erpx_identity_access_server::public::assignment_http::IamPlatformAssignmentHttpTarget>,
    platform_user_access_targets: &mut Vec<erpx_identity_access_server::public::user_access_http::IamPlatformUserAccessHttpTarget>,
) -> Result<(), &'static str> {
    let platform_administration_store = Arc::new(
        erpx_platform_administration_server::public::platform_operations::PgPlatformAdministration::new(
            pools[0].clone(),
            config
                .holdings
                .iter()
                .enumerate()
                .filter(|(_, h)| {
                    !matches!(h.registration.holding_id.as_str(), "h003" | "erpx")
                })
                .map(|(i, h)| {
                    erpx_platform_administration_server::public::platform_operations::PlatformHoldingDatabase {
                        identity: erpx_platform_administration_server::public::platform_operations::PlatformHoldingIdentity {
                            id: h.registration.holding_id.as_str().to_owned(),
                            slug: h.registration.slug.clone(),
                            display_name: h.registration.slug.clone(),
                        },
                        pool: pools[i + 1].clone(),
                    }
                })
                .collect(),
            holding_files.clone(),
        )
        .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?,
    );
    let platform_administration_slots = vec![
        erpx_platform_administration_server::public::platform_operations::PlatformResourceSlot {
            id: "h004".into(),
            write: "H004_DB".into(),
            read: "H004_READ_DB".into(),
            files: "H004_FILES".into(),
            beta: false,
            internal: false,
        },
    ];
    let platform_administration_holdings: Vec<
        erpx_platform_administration_server::public::platform_operations::PlatformHoldingIdentity,
    > = config
        .holdings
        .iter()
        .map(|h| {
            erpx_platform_administration_server::public::platform_operations::PlatformHoldingIdentity {
                id: h.registration.holding_id.as_str().to_owned(),
                slug: h.registration.slug.clone(),
                display_name: h.registration.slug.clone(),
            }
        })
        .collect();
    for (i, holding) in config.holdings.iter().enumerate() {
        let Some(companies) = config
            .platform_administration_companies
            .get(&holding.registration.holding_id)
        else {
            continue;
        };
        if companies.len() > 1 {
            return Err("PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID");
        }
        for company in companies {
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?,
            );
            let executive = control_read.map(|read| {
                Arc::new(
                    erpx_platform_administration_server::public::platform_executive::PgPlatformExecutive::new(
                        pools[0].clone(),
                        read.clone(),
                    ),
                )
            });
            let platform_backend = Arc::new(
                crate::platform_administration::PlatformAdministrationBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::platform_administration::PlatformAdministrationService::new(
                        authorizer,
                        crate::platform_administration::PlatformAdministrationConfiguration::new(
                            crate::platform_administration::PlatformAdministrationConfigurationInput {
                                holding: holding.registration.holding_id.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                company: company.clone(),
                                store: platform_administration_store.clone(),
                                slots: platform_administration_slots.clone(),
                                holdings: platform_administration_holdings.clone(),
                                control: pools[0].clone(),
                                executive: executive.clone(),
                            },
                        )
                        .with_billing_forecast_holdings(
                            config.platform_billing_forecast_holdings.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ),
            );
            if executive.is_some() {
                platform_executive_targets.push(
                    erpx_platform_administration_server::public::platform_executive::PlatformExecutiveHttpTarget {
                        host: holding.host.clone(),
                        backend: platform_backend.clone(),
                    },
                );
            }
            platform_administration_targets.push(
                erpx_platform_administration_server::public::platform_operations::PlatformHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_backend.clone(),
                },
            );
            platform_projection_targets.push(
                erpx_platform_administration_server::public::platform_operations_projection::PlatformOperationsProjectionHttpTarget {
                    host: holding.host.clone(),
                    backend: platform_backend.clone(),
                },
            );
            let platform_iam_backend = Arc::new(crate::platform_iam::PlatformIamBackend::new(
                config.policy.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                Arc::new(crate::platform_iam::PlatformIamService::new(
                    Arc::new(
                        HoldingWorkAuthorizer::new(
                            pools[0].clone(),
                            pools[i + 1].clone(),
                            holding.registration.holding_id.clone(),
                            (*config.policy).clone(),
                            clock.clone(),
                            config.holdings_registry.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_PLATFORM_IAM_CONFIGURATION_INVALID")?,
                    ),
                    crate::platform_iam::PlatformIamConfiguration::new(
                        holding.registration.holding_id.clone(),
                        holding.registration.slug.clone(),
                        company.clone(),
                        pools[0].clone(),
                        pools[i + 1].clone(),
                    ),
                    Arc::new(SharedClock(clock.clone())),
                )),
            ));
            platform_iam_targets.push(
                erpx_identity_access_server::public::iam_roles_http::IamPlatformRolesReviewsHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_iam_backend.clone(),
                },
            );
            for product in config.policy.products.iter().filter(|p| {
                p.holding_id == holding.registration.holding_id
                    && matches!(
                        p.host.as_str(),
                        "admin.jesadakorn.com" | "erpx-internal.jesadakorn.com"
                    )
            }) {
                platform_iam_targets.push(
                    erpx_identity_access_server::public::iam_roles_http::IamPlatformRolesReviewsHttpTarget {
                        host: product.host.clone(),
                        origin: format!("https://{}", product.host),
                        backend: platform_iam_backend.clone(),
                    },
                );
            }
            platform_assignment_targets.push(
                erpx_identity_access_server::public::assignment_http::IamPlatformAssignmentHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_iam_backend.clone(),
                },
            );
            platform_user_access_targets.push(
                erpx_identity_access_server::public::user_access_http::IamPlatformUserAccessHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_iam_backend.clone(),
                },
            );
        }
    }
    Ok(())
}

pub(super) fn build_executive_connection_targets(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: &Arc<dyn Clock + Send + Sync>,
    executive_connection_targets: &mut Vec<erpx_platform_runtime_server::public::executive_connections::ExecutiveConnectionsHttpTarget>,
) -> Result<(), &'static str> {
    for (i, holding) in config.holdings.iter().enumerate() {
        let holding_id = holding.registration.holding_id.clone();
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_EXECUTIVE_CONNECTIONS_CONFIGURATION_INVALID")?,
        );
        let inspector = Arc::new(
            erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_EXECUTIVE_CONNECTIONS_CONFIGURATION_INVALID")?,
        );
        let store = Arc::new(
            erpx_platform_runtime_server::public::executive_connections::PgExecutiveConnections::new(
                pools[0].clone(),
                pools[i + 1].clone(),
            ),
        );
        let service = Arc::new(
            crate::executive_connections::ExecutiveConnectionsService::new(
                authorizer,
                inspector,
                store,
                holding_id,
                Arc::new(SharedClock(clock.clone())),
            ),
        );
        let backend = Arc::new(
            crate::executive_connections::ExecutiveConnectionsBackend::new(
                config.policy.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                service,
            ),
        );
        executive_connection_targets.push(
            crate::executive_connections::executive_connections_target(
                holding.host.clone(),
                holding.registration.slug.clone(),
                backend,
            ),
        );
    }
    Ok(())
}

pub(super) fn build_commercial_package_grant_targets(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: &Arc<dyn Clock + Send + Sync>,
    grants: &CommercialPackageGrantsConfiguration,
    targets: &mut Vec<erpx_commercial_server::public::purchases::PackageGrantsHttpTarget>,
) {
    let holdings: BTreeMap<HoldingId, DatabasePool> = config
        .holdings
        .iter()
        .enumerate()
        .map(|(index, holding)| {
            (
                holding.registration.holding_id.clone(),
                pools[index + 1].clone(),
            )
        })
        .collect();
    let clock = Arc::new(crate::commercial::CommercialClock::new(clock.clone()));
    for holding in &config.holdings {
        targets.push(
            erpx_commercial_server::public::purchases::PackageGrantsHttpTarget {
                host: holding.host.clone(),
                origin: format!("https://{}", holding.host),
                backend: Arc::new(crate::commercial::CommercialPackageGrantsBackend::new(
                    crate::commercial::CommercialPackageGrantsConfiguration::new(
                        holding.host.clone(),
                        holding.registration.holding_id.clone(),
                        holding.registration.slug.clone(),
                        pools[0].clone(),
                        config.policy.clone(),
                        config.holdings_registry.clone(),
                        holdings.clone(),
                        grants.signer.clone(),
                        clock.clone(),
                    ),
                )),
            },
        );
    }
}
