use super::*;

pub(super) fn mount_support_ticket(
    mut router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Router, &'static str> {
    let catalogue = Arc::new(
        current_package_catalogue()
            .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
    );
    let mut targets = Vec::new();
    let mut read_targets = Vec::new();
    let mut sla_read_targets = Vec::new();
    let mut support_history_targets = Vec::new();
    for (holding_id, company) in &config.support_ticket_writes {
        let index = config
            .holdings
            .iter()
            .position(|h| &h.registration.holding_id == holding_id)
            .ok_or("PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?;
        let holding = &config.holdings[index];
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
        );
        let read_service = Arc::new(SupportTicketReadService {
            authorizer: authorizer.clone(),
            holding: holding_id.clone(),
            company: company.clone(),
            catalogue: catalogue.clone(),
            clock: Arc::new(SharedClock(clock.clone())),
        });
        read_targets.push(SupportReadHttpTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            service: read_service.clone(),
        });
        support_history_targets.push(
            erpx_support_server::public::support_event_history_http::SupportEventHistoryHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                origin: format!("https://{}", holding.host),
                backend: Arc::new(SupportEventHistoryBackend::new(
                    config.policy.clone(),
                    Arc::new(FieldServiceReadScopeHeaders),
                    read_service.clone(),
                )),
            },
        );
        sla_read_targets.push(
            erpx_support_server::public::sla_policy_read_http::SlaPolicyReadHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                origin: format!("https://{}", holding.host),
                backend: Arc::new(SlaPolicyReadBackend::new(
                    config.policy.clone(),
                    Arc::new(FieldServiceReadScopeHeaders),
                    read_service,
                )),
            },
        );
        targets.push(SupportTicketHttpTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            command: Arc::new(SupportTicketCommand {
                authorizer,
                holding: holding_id.clone(),
                company: company.clone(),
                catalogue: catalogue.clone(),
                clock: Arc::new(SharedClock(clock.clone())),
            }),
        });
    }
    router = router.merge(
        support_ticket_http_router(
            config.policy.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
    );
    router = router.merge(
        support_read_http_router(
            config.policy.clone(),
            config.holdings_registry.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            read_targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
    );
    router = router.merge(
        erpx_support_server::public::sla_policy_read_http::sla_policy_read_http_router(
            sla_read_targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_SLA_POLICY_CONFIGURATION_INVALID")?,
    );
    router = router.merge(
        erpx_support_server::public::support_event_history_http::support_event_history_http_router(
            support_history_targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_EVENT_HISTORY_CONFIGURATION_INVALID")?,
    );
    Ok(router)
}

pub(super) fn mount_support_evidence(
    mut router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Router, &'static str> {
    let catalogue = Arc::new(
        current_package_catalogue()
            .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?,
    );
    let mut targets = Vec::new();
    for (holding_id, company) in &config.support_evidence_writes {
        let index = config
            .holdings
            .iter()
            .position(|h| &h.registration.holding_id == holding_id)
            .ok_or("PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?;
        let holding = &config.holdings[index];
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?,
        );
        targets.push(SupportEvidenceHttpTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            command: Arc::new(SupportEvidenceCommand {
                authorizer,
                holding: holding_id.clone(),
                company: company.clone(),
                catalogue: catalogue.clone(),
                clock: Arc::new(SharedClock(clock.clone())),
            }),
        });
    }
    router = router.merge(
        support_evidence_http_router(
            config.policy.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?,
    );
    Ok(router)
}

pub(super) fn mount_support_sla(
    mut router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Router, &'static str> {
    let catalogue = Arc::new(
        current_package_catalogue()
            .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?,
    );
    let mut targets = Vec::new();
    for (holding_id, company) in &config.support_sla_writes {
        let index = config
            .holdings
            .iter()
            .position(|h| &h.registration.holding_id == holding_id)
            .ok_or("PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?;
        let holding = &config.holdings[index];
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?,
        );
        targets.push(SupportSlaHttpTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            command: Arc::new(SupportSlaCommand {
                authorizer,
                holding: holding_id.clone(),
                company: company.clone(),
                catalogue: catalogue.clone(),
                clock: Arc::new(SharedClock(clock.clone())),
            }),
        });
    }
    router = router.merge(
        support_sla_http_router(
            config.policy.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?,
    );
    Ok(router)
}

pub(super) fn mount_support_session(
    mut router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Router, &'static str> {
    let catalogue = Arc::new(
        current_package_catalogue()
            .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?,
    );
    let mut targets = Vec::new();
    for (holding_id, company) in &config.support_session_writes {
        let index = config
            .holdings
            .iter()
            .position(|h| &h.registration.holding_id == holding_id)
            .ok_or("PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?;
        let holding = &config.holdings[index];
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?,
        );
        targets.push(SupportSessionHttpTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            command: Arc::new(SupportSessionCommand {
                authorizer,
                holding: holding_id.clone(),
                company: company.clone(),
                catalogue: catalogue.clone(),
                clock: Arc::new(SharedClock(clock.clone())),
            }),
        });
    }
    router = router.merge(
        support_session_http_router(
            config.policy.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?,
    );
    Ok(router)
}

pub(super) fn mount_support_incident(
    mut router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Router, &'static str> {
    let catalogue = Arc::new(
        current_package_catalogue()
            .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?,
    );
    let mut targets = Vec::new();
    for (holding_id, company) in &config.support_incident_writes {
        let index = config
            .holdings
            .iter()
            .position(|h| &h.registration.holding_id == holding_id)
            .ok_or("PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?;
        let holding = &config.holdings[index];
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?,
        );
        targets.push(SupportIncidentHttpTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            command: Arc::new(SupportIncidentCommand {
                authorizer,
                holding: holding_id.clone(),
                company: company.clone(),
                catalogue: catalogue.clone(),
                clock: Arc::new(SharedClock(clock.clone())),
            }),
        });
    }
    router = router.merge(
        support_incident_http_router(
            config.policy.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            targets,
        )
        .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?,
    );
    Ok(router)
}
