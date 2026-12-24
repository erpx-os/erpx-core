//! Native Support ticket workspace/detail readback. Account/Holding cookies,
//! the rendered work-context CAS, the selected assignment and the Support
//! purchase are verified again inside the owner read. This layer supplies no
//! authority of its own.
use erpx_assets_server::public::record_source::read_record_source as read_asset_source;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest,
};
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_pms_server::public::record_source::read_record_source as read_pms_source;
use erpx_pos_server::public::record_source::read_record_source as read_pos_source;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId, UserId};
use erpx_support_server::public::support_ticket_read::{
    SupportReadScope, SupportRecipient, SupportSourceReference, SupportTicketWorkspaceRow,
    parse_source_link,
    read_customer_contact_notes, read_evidence_items, read_evidence_ticket,
    read_incident_candidates, read_incident_detail, read_incident_history, read_incident_links,
    read_incident_workspace, read_incident_workspace_tickets, read_order_recipients,
    read_order_sources, read_session_capabilities, read_session_capability_history,
    read_session_context, read_session_context_evidence, read_session_history,
    read_session_tickets, read_session_workspace, read_sla_alerts, read_sla_policies,
    read_sla_policy_records, read_sla_tickets, read_ticket_actor_eligible, read_ticket_detail,
    read_ticket_history, read_ticket_incidents, read_ticket_recipients, read_ticket_workspace,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

#[derive(Clone)]
pub struct SupportTicketReadService<C> {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> SupportTicketReadService<C> {
    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![
                        "support.read".into(),
                        "records.read".into(),
                    ]),
                    module: None,
                    destination: "support.workspace.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let new_work = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::NewWork,
                        )
                        .await?;
                        let rows = read_ticket_workspace(c, &scope).await?;
                        let mut items = Vec::with_capacity(rows.len());
                        for row in rows {
                            if source_visible(
                                c,
                                current,
                                &company,
                                &catalogue,
                                clock.as_ref(),
                                row.source_record_json.as_deref(),
                            )
                            .await?
                            {
                                items.push(ticket_workspace_item(&row));
                            }
                        }
                        let can_create = current.has_permission("records.write") && new_work;
                        let can_create_order = current.has_permission("support.create")
                            && current.has_permission("commerce.read")
                            && new_work;
                        let sources = if can_create_order && new_work {
                            read_order_sources(c, &scope)
                                .await?
                                .into_iter()
                                .map(|source| {
                                    json!({
                                        "id": source.id,
                                        "number": source.number,
                                        "version": source.version,
                                        "customer_name": source.customer_name,
                                    })
                                })
                                .collect::<Vec<_>>()
                        } else {
                            Vec::new()
                        };
                        Ok(json!({
                            "items": items,
                            "sources": sources,
                            "canCreate": can_create,
                            "canCreateOrder": can_create_order,
                            "ownReportsOnly": !current.has_permission("support.read"),
                        }))
                    })
                },
            )
            .await
    }

    pub async fn detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![
                        "support.read".into(),
                        "records.read".into(),
                    ]),
                    module: None,
                    destination: "support.ticket.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let settle = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::SettleExisting,
                        )
                        .await?;
                        let new_work = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::NewWork,
                        )
                        .await?;
                        let Some(row) = read_ticket_detail(c, &scope, &id).await? else {
                            return Err(not_found().into());
                        };
                        let source_kind = row["source_kind"].as_str().unwrap_or_default();
                        let managed = source_kind == "field_service";
                        let source_raw = row["source_record_json"].as_str();
                        if !source_visible(
                            c,
                            current,
                            &company,
                            &catalogue,
                            clock.as_ref(),
                            source_raw,
                        )
                        .await?
                        {
                            return Err(not_found().into());
                        }
                        let support_read = current.has_permission("support.read");
                        let support_manage = current.has_permission("support.manage");
                        let support_work = current.has_permission("support.work");
                        let owner = row["owner_id"].as_str();
                        let resolved_by = row["resolved_by"].as_str();
                        let status = row["status"].as_str().unwrap_or_default();
                        let order_id = row["order_id"].as_str();
                        let clock_value = row["sla_clock_json"]
                            .as_str()
                            .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
                        let owner_eligible = row["owner_eligible"].as_i64().unwrap_or(0) > 0;
                        let now = clock.now().get();
                        let incidents = if support_read {
                            read_ticket_incidents(c, &id).await?
                        } else {
                            Vec::new()
                        };
                        let recipients = if support_read && settle {
                            read_ticket_recipients(c, &scope, &id).await?
                        } else {
                            Vec::new()
                        };
                        let history_events = read_ticket_history(c, &id).await?;
                        let notes = match (support_manage, order_id) {
                            (true, Some(order_id)) => {
                                read_customer_contact_notes(c, &company, order_id).await?
                            }
                            _ => Vec::new(),
                        };
                        let policies = if support_manage
                            && status == "open"
                            && clock_value.is_none()
                            && new_work
                            && !managed
                        {
                            read_sla_policies(c, &company).await?
                        } else {
                            Vec::new()
                        };
                        let can_work = support_work
                            && owner == Some(current.user_id().as_str())
                            && owner_eligible
                            && settle
                            && !managed;
                        let can_manage = support_manage && settle && !managed;
                        let can_report = source_kind != "sales_order"
                            && row["created_by"].as_str() == Some(current.user_id().as_str())
                            && current.has_permission("records.write")
                            && settle
                            && !managed;
                        let can_confirm = support_manage
                            && !same_person(current, owner)
                            && !same_person(current, resolved_by)
                            && settle
                            && !managed;
                        let can_read_order =
                            order_id.is_some() && current.has_permission("commerce.read");
                        let can_reopen = support_manage && new_work && !managed;
                        Ok(json!({
                            "incidents": incidents,
                            "now": now,
                            "row": row,
                            "recipients": recipients,
                            "history": history_events,
                            "notes": notes,
                            "canWork": can_work,
                            "canManage": can_manage,
                            "canReport": can_report,
                            "canConfirm": can_confirm,
                            "canReadOrder": can_read_order,
                            "slaClock": clock_value,
                            "slaPolicies": policies,
                            "managedInFieldService": managed,
                            "canReopen": can_reopen,
                        }))
                    })
                },
            )
            .await
    }

    pub async fn recipients<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        order_id: String,
    ) -> Result<Vec<SupportRecipient>, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.recipients.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let order_id = order_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::SettleExisting,
                        )
                        .await?;
                        read_order_recipients(c, &scope, &order_id)
                            .await})
                },
            )
            .await
    }

    pub async fn incident_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.incidents.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.incidents",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let new_work = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.incidents",
                            CapabilityPurpose::NewWork,
                        )
                        .await?;
                        let items = read_incident_workspace(c, &scope).await?;
                        let tickets = if new_work {
                            read_incident_workspace_tickets(c, &scope).await?
                        } else {
                            Vec::new()
                        };
                        let can_manage = current.has_permission("support.manage") && new_work;
                        Ok(json!({
                            "items": items,
                            "tickets": tickets,
                            "canManage": can_manage,
                        }))
                    })
                },
            )
            .await
    }

    pub async fn incident_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.incident.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.incidents",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let settle = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.incidents",
                            CapabilityPurpose::SettleExisting,
                        )
                        .await?;
                        let new_work = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.incidents",
                            CapabilityPurpose::NewWork,
                        )
                        .await?;
                        let Some(row) = read_incident_detail(c, &scope, &id).await? else {
                            return Err(incident_not_found().into());
                        };
                        let links = read_incident_links(c, &id).await?;
                        let mut recipients = Vec::new();
                        if let Some(ticket_id) = links.first().and_then(|link| link["id"].as_str())
                        {
                            require_purchase(
                                c,
                                current,
                                &catalogue,
                                clock.as_ref(),
                                "support.tickets",
                                CapabilityPurpose::History,
                            )
                            .await?;
                            let Some(ticket) = read_ticket_detail(c, &scope, ticket_id).await?
                            else {
                                return Err(ticket_not_found().into());
                            };
                            if !source_visible(
                                c,
                                current,
                                &company,
                                &catalogue,
                                clock.as_ref(),
                                ticket["source_record_json"].as_str(),
                            )
                            .await?
                            {
                                return Err(ticket_not_found().into());
                            }
                            if settle && let Some(order_id) = ticket["order_id"].as_str() {
                                require_purchase(
                                    c,
                                    current,
                                    &catalogue,
                                    clock.as_ref(),
                                    "support.tickets",
                                    CapabilityPurpose::SettleExisting,
                                )
                                .await?;
                                recipients = read_order_recipients(c, &scope, order_id).await?;
                            }
                        }
                        let candidates = read_incident_candidates(
                            c,
                            &company,
                            row["branch_id"].as_str(),
                            row["department_id"].as_str(),
                            &id,
                        )
                        .await?;
                        let history = read_incident_history(c, &id).await?;
                        let base_manage = current.has_permission("support.manage");
                        let can_manage = base_manage && settle;
                        let can_work = current.has_permission("support.work")
                            && same_person(current, row["owner_id"].as_str())
                            && row["owner_eligible"].as_i64().unwrap_or(0) > 0
                            && settle;
                        let can_review = base_manage
                            && row["reviewer_eligible"].as_i64().unwrap_or(0) > 0
                            && settle;
                        let can_reopen = base_manage && new_work;
                        Ok(json!({
                            "row": row,
                            "links": links,
                            "recipients": recipients,
                            "candidates": candidates,
                            "history": history,
                            "canManage": can_manage,
                            "canWork": can_work,
                            "canReview": can_review,
                            "canReopen": can_reopen,
                        }))
                    })
                },
            )
            .await
    }

    /// Native Support ticket event history.
    pub async fn ticket_event_history<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.holding.clone();
        let company = self.company.clone();
        let expected_company = company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.ticket.events".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        current.require_permission("support.read")?;
                        history_selector(&id, "SUPPORT_TICKET_HISTORY_ID_INVALID")?;
                        let read_scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let Some(row) = read_ticket_detail(c, &read_scope, &id).await? else {
                            return Err(not_found().into());
                        };
                        if !source_visible(
                            c,
                            current,
                            &company,
                            &catalogue,
                            clock.as_ref(),
                            row["source_record_json"].as_str(),
                        )
                        .await?
                        {
                            return Err(not_found().into());
                        }
                        let scope = erpx_support_server::public::support_event_history::SupportEventHistoryScope {
                            company_id: company.as_str().to_owned(),
                            user_id: current.user_id().as_str().to_owned(),
                            support_read: true,
                        };
                        erpx_support_server::public::support_event_history::load_ticket_history(c, scope, &id)
                            .await
                            .map_err(Into::into)
                    })
                },
            )
            .await
    }

    /// Native Support incident event history.
    pub async fn incident_event_history<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.holding.clone();
        let company = self.company.clone();
        let expected_company = company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.incident.events".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        current.require_permission("support.read")?;
                        history_selector(&id, "SUPPORT_INCIDENT_HISTORY_ID_INVALID")?;
                        let read_scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.incidents",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        if read_incident_detail(c, &read_scope, &id).await?.is_none() {
                            return Err(incident_not_found().into());
                        }
                        let scope = erpx_support_server::public::support_event_history::SupportEventHistoryScope {
                            company_id: company.as_str().to_owned(),
                            user_id: current.user_id().as_str().to_owned(),
                            support_read: true,
                        };
                        erpx_support_server::public::support_event_history::load_incident_history(c, scope, &id)
                            .await
                            .map_err(Into::into)
                    })
                },
            )
            .await
    }

    /// Native Support SLA policy point read.
    pub async fn sla_policy_point<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.sla.policy".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.sla",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let new_work = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.sla",
                            CapabilityPurpose::NewWork,
                        )
                        .await?;
                        let scope = erpx_support_server::public::sla_policy_read::SlaPolicyReadScope {
                            company_id: company.as_str().to_owned(),
                            user_id: current.user_id().as_str().to_owned(),
                            support_manage: current.has_permission("support.manage"),
                            support_read: true,
                            new_work,
                        };
                        erpx_support_server::public::sla_policy_read::load_policy_point(
                            c, scope, &id,
                        )
                        .await
                        .map_err(Into::into)
                    })
                },
            )
            .await
    }

    /// Native Support SLA policy-work read.
    pub async fn sla_policy_work<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.sla.policy.work".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.sla",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let new_work = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.sla",
                            CapabilityPurpose::NewWork,
                        )
                        .await?;
                        let scope = erpx_support_server::public::sla_policy_read::SlaPolicyReadScope {
                            company_id: company.as_str().to_owned(),
                            user_id: current.user_id().as_str().to_owned(),
                            support_manage: current.has_permission("support.manage"),
                            support_read: true,
                            new_work,
                        };
                        erpx_support_server::public::sla_policy_read::load_policy_work(c, scope)
                            .await
                            .map_err(Into::into)
                    })
                },
            )
            .await
    }

    pub async fn sla_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.sla.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.sla",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let new_work = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.sla",
                            CapabilityPurpose::NewWork,
                        )
                        .await?;
                        let settle = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.sla",
                            CapabilityPurpose::SettleExisting,
                        )
                        .await?;
                        let manage_company = current.has_permission("support.manage")
                            && scope.branch_id.is_none()
                            && scope.department_id.is_none();
                        let mut policies = Vec::new();
                        for policy in read_sla_policy_records(c, &company, &scope.user_id).await? {
                            let parsed: Value = serde_json::from_str(&policy.policy_json)
                                .map_err(|_| invalid_read())?;
                            let can_approve = manage_company
                                && !same_person(current, Some(policy.created_by.as_str()))
                                && policy.status == "draft"
                                && policy.actor_eligible > 0
                                && new_work;
                            policies.push(json!({
                                "id": policy.id,
                                "name": policy.name,
                                "version": policy.version,
                                "status": policy.status,
                                "createdBy": policy.created_by,
                                "policy": parsed,
                                "canApprove": can_approve,
                            }));
                        }
                        let mut items = Vec::new();
                        for ticket in read_sla_tickets(c, &scope).await? {
                            let clock_value: Value = serde_json::from_str(&ticket.sla_clock_json)
                                .map_err(|_| invalid_read())?;
                            items.push(json!({
                                "id": ticket.id,
                                "title": ticket.title,
                                "status": ticket.status,
                                "ownerId": ticket.owner_id.unwrap_or_else(|| "null".into()),
                                "policyId": ticket.sla_policy_id.unwrap_or_else(|| "null".into()),
                                "policyVersion": ticket.sla_policy_version.unwrap_or(0),
                                "clock": clock_value,
                            }));
                        }
                        let mut alerts = read_sla_alerts(c, &scope).await?;
                        if !settle {
                            for alert in &mut alerts {
                                if let Some(object) = alert.as_object_mut() {
                                    object.insert("can_ack".into(), json!(0));
                                }
                            }
                        }
                        Ok(json!({
                            "alerts": alerts,
                            "policies": policies,
                            "items": items,
                            "canManage": manage_company && settle,
                            "canCreate": manage_company && new_work,
                            "now": clock.now().get(),
                        }))
                    })
                },
            )
            .await
    }

    pub async fn session_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.sessions.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        let (rows, tickets) =
                            session_read(c, current, &catalogue, clock.as_ref(), &scope).await?;
                        Ok(json!({
                            "actorId": current.user_id().as_str(),
                            "rows": rows,
                            "tickets": tickets,
                        }))
                    })
                },
            )
            .await
    }

    pub async fn session_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("support.read".into()),
                    module: None,
                    destination: "support.session.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        let (rows, _) =
                            session_read(c, current, &catalogue, clock.as_ref(), &scope).await?;
                        let Some(row) = rows
                            .iter()
                            .find(|row| row["id"].as_str() == Some(id.as_str()))
                            .cloned()
                        else {
                            return Err(session_not_found().into());
                        };
                        let capabilities = read_session_capabilities(c, &id).await?;
                        let history = read_session_history(c, &id).await?;
                        let capability_history = read_session_capability_history(c, &id).await?;
                        let has_context = capabilities.iter().any(|capability| {
                            capability["code"].as_str() == Some("customer_order_context")
                                && capability["status"].as_str() == Some("active")
                        });
                        let needs_context = row["requested_for"].as_str()
                            == Some(current.user_id().as_str())
                            && row["effective_status"].as_str() == Some("approved")
                            && has_context;
                        let context = if needs_context {
                            require_purchase(
                                c,
                                current,
                                &catalogue,
                                clock.as_ref(),
                                "support.tickets",
                                CapabilityPurpose::SettleExisting,
                            )
                            .await?;
                            if !current.has_permission("support.work") {
                                return Err(permission_required().into());
                            }
                            let Some(mut context) =
                                read_session_context(c, &scope, &id, clock.now().get()).await?
                            else {
                                return Err(capability_required().into());
                            };
                            let ticket_id =
                                context["ticket_id"].as_str().unwrap_or_default().to_owned();
                            let evidence =
                                read_session_context_evidence(c, &ticket_id, &id).await?;
                            context["evidence"] = json!(evidence);
                            Some(context)
                        } else {
                            None
                        };
                        Ok(json!({
                            "row": row,
                            "capabilities": capabilities,
                            "history": history,
                            "capabilityHistory": capability_history,
                            "context": context,
                        }))
                    })
                },
            )
            .await
    }

    pub async fn evidence<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || read_workspace(workspace, &expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![
                        "support.read".into(),
                        "records.read".into(),
                    ]),
                    module: None,
                    destination: "support.evidence.read".into(),
                    api: true,
                },
                SupportReadSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let scope = support_scope(current);
                        let support_read = current.has_permission("support.read");
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.evidence",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        require_purchase(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.tickets",
                            CapabilityPurpose::History,
                        )
                        .await?;
                        let Some(row) = read_evidence_ticket(c, &scope, &id).await? else {
                            return Err(evidence_ticket_not_found(support_read).into());
                        };
                        if !source_visible(
                            c,
                            current,
                            &company,
                            &catalogue,
                            clock.as_ref(),
                            row["source_record_json"].as_str(),
                        )
                        .await?
                        {
                            return Err(ticket_not_found().into());
                        }
                        if !support_read {
                            return Ok(json!({
                                "items": [],
                                "canChange": false,
                                "canShare": false,
                            }));
                        }
                        let settle = purchase_allowed(
                            c,
                            current,
                            &catalogue,
                            clock.as_ref(),
                            "support.evidence",
                            CapabilityPurpose::SettleExisting,
                        )
                        .await?;
                        let items = read_evidence_items(c, &id).await?;
                        let source_kind = row["source_kind"].as_str().unwrap_or_default();
                        let status = row["status"].as_str().unwrap_or_default();
                        let actor_eligible = source_kind != "field_service"
                            && read_ticket_actor_eligible(c, &id, &scope.user_id).await?;
                        let mutable = source_kind != "field_service"
                            && !attachments_read_only()
                            && actor_eligible
                            && matches!(status, "open" | "in_progress" | "waiting_customer");
                        let manage = current.has_permission("support.manage");
                        let can_change = mutable
                            && (manage
                                || (current.has_permission("support.work")
                                    && row["owner_id"].as_str() == Some(scope.user_id.as_str())
                                    && row["owner_eligible"].as_i64().unwrap_or(0) > 0));
                        let can_share = mutable && manage;
                        Ok(json!({
                            "items": items,
                            "canChange": can_change && settle,
                            "canShare": can_share && settle,
                        }))
                    })
                },
            )
            .await
    }
}

/// Shared session workspace projection used by both the list and the detail
/// read so the expiry and capability gates stay identical.
async fn session_read<C: Clock>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    clock: &C,
    scope: &SupportReadScope,
) -> Result<(Vec<Value>, Vec<Value>), Error> {
    require_purchase(
        c,
        current,
        catalogue,
        clock,
        "support.tickets",
        CapabilityPurpose::History,
    )
    .await?;
    let new_work = purchase_allowed(
        c,
        current,
        catalogue,
        clock,
        "support.tickets",
        CapabilityPurpose::NewWork,
    )
    .await?;
    let settle = purchase_allowed(
        c,
        current,
        catalogue,
        clock,
        "support.tickets",
        CapabilityPurpose::SettleExisting,
    )
    .await?;
    let now = clock.now().get();
    let user = current.user_id().as_str();
    let manage = current.has_permission("support.manage");
    let mut rows = Vec::new();
    for mut row in read_session_workspace(c, scope).await? {
        let status = row["status"].as_str().unwrap_or_default().to_owned();
        let expires = row["expires_at"].as_i64().unwrap_or(i64::MAX);
        let expired = expires <= now;
        let effective = if matches!(status.as_str(), "pending" | "approved") && expired {
            "expired".to_owned()
        } else {
            status.clone()
        };
        let eligible = row["can_review"].as_i64().unwrap_or(0) > 0 && manage;
        let created_by = row["created_by"].as_str().unwrap_or_default().to_owned();
        let requested_for = row["requested_for"].as_str().unwrap_or_default().to_owned();
        let can_review = status == "pending"
            && !expired
            && created_by != user
            && requested_for != user
            && eligible;
        let can_manage = status == "approved" && !expired && eligible;
        row["effective_status"] = json!(effective);
        row["canReview"] = json!(can_review && settle);
        row["canManage"] = json!(can_manage && settle);
        row["canApprove"] = json!(can_review && new_work);
        row["canIssueCapability"] = json!(can_manage && new_work);
        rows.push(row);
    }
    let tickets = if new_work {
        read_session_tickets(c, scope).await?
    } else {
        Vec::new()
    };
    Ok((rows, tickets))
}

#[derive(Clone)]
struct SupportReadSources;
impl HoldingWorkSourcePreparation for SupportReadSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_commercial_server::public::purchases::lock_commercial_authority_sources(c).await?;
            Ok(())
        })
    }
}

fn read_workspace(
    workspace: impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError>,
    company: &CompanyId,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    let mut selected = workspace()?;
    selected.mutation = false;
    if &selected.company_id != company {
        return Err(scope_required());
    }
    Ok(selected)
}

pub(crate) fn support_scope(current: &AuthorizedWorkContext) -> SupportReadScope {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    SupportReadScope {
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().into()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().into()),
        user_id: current.user_id().as_str().into(),
        assignment_id: assignment.id.as_str().into(),
        role: assignment.role.clone(),
        support_read: current.has_permission("support.read"),
        records_read: current.has_permission("records.read"),
        support_create: current.has_permission("support.create"),
        support_work: current.has_permission("support.work"),
        support_manage: current.has_permission("support.manage"),
        commerce_read: current.has_permission("commerce.read"),
    }
}

fn same_person(current: &AuthorizedWorkContext, id: Option<&str>) -> bool {
    id.and_then(|value| UserId::new(value).ok())
        .is_some_and(|value| current.same_person_user(&value))
}

async fn require_purchase<C: Clock>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    clock: &C,
    capability: &str,
    purpose: CapabilityPurpose,
) -> Result<(), Error> {
    let mut reader = PgCompanyPurchaseReader::new(
        current.holding_id().clone(),
        current.selection().workspace().company_id.clone(),
        c,
        catalogue,
    );
    let inspection = reader
        .inspect(
            &PurchaseRequest {
                capabilities: vec![capability.into()],
                purpose,
                mode: PackageEnforcementMode::Enforced,
            },
            clock.now(),
        )
        .await?;
    inspection.require_allowed().map(|_| ()).map_err(Into::into)
}

async fn purchase_allowed<C: Clock>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    clock: &C,
    capability: &str,
    purpose: CapabilityPurpose,
) -> Result<bool, Error> {
    let mut reader = PgCompanyPurchaseReader::new(
        current.holding_id().clone(),
        current.selection().workspace().company_id.clone(),
        c,
        catalogue,
    );
    let inspection = reader
        .inspect(
            &PurchaseRequest {
                capabilities: vec![capability.into()],
                purpose,
                mode: PackageEnforcementMode::Enforced,
            },
            clock.now(),
        )
        .await?;
    Ok(inspection.require_allowed().is_ok())
}

fn assignment_visible(
    current: &AuthorizedWorkContext,
    branch: Option<&str>,
    department: Option<&str>,
) -> bool {
    let assignment = current.selection().assignment();
    match assignment.scope_kind {
        WorkScopeKind::Holding => true,
        WorkScopeKind::Branch => assignment
            .scope_node_id
            .as_ref()
            .is_some_and(|node| Some(node.as_str()) == branch),
        WorkScopeKind::Department => assignment
            .scope_node_id
            .as_ref()
            .is_some_and(|node| Some(node.as_str()) == department),
    }
}

fn source_scope_visible(
    current: &AuthorizedWorkContext,
    branch: Option<&str>,
    department: Option<&str>,
) -> bool {
    let workspace = current.selection().workspace();
    if workspace
        .branch_id
        .as_ref()
        .is_some_and(|selected| Some(selected.as_str()) != branch)
    {
        return false;
    }
    if workspace
        .department_id
        .as_ref()
        .is_some_and(|selected| Some(selected.as_str()) != department)
    {
        return false;
    }
    assignment_visible(current, branch, department)
}

/// Apply the same owner authority as the retained typed-source link. A source
/// that is absent, out of scope, denied or module-gated hides the ticket.
async fn source_visible<C: Clock>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    clock: &C,
    raw: Option<&str>,
) -> Result<bool, Error> {
    let Some(raw) = raw else {
        return Ok(true);
    };
    let Some(reference) = parse_source_link(raw) else {
        return Ok(false);
    };
    let SupportSourceReference { kind, id, .. } = reference;
    match kind.as_str() {
        "pos_sale" => {
            if !current.has_permission("pos.read")
                || current.selection().workspace().department_id.is_some()
            {
                return Ok(false);
            }
            if !source_purchase_allowed(c, current, catalogue, clock, "pos.sales").await? {
                return Ok(false);
            }
            let Some(source) = read_pos_source(c, company, &id).await? else {
                return Ok(false);
            };
            let record = source.data();
            Ok(source_scope_visible(
                current,
                record.branch_id.as_deref(),
                record.department_id.as_deref(),
            ))
        }
        "asset" => {
            if !current.has_permission("records.read")
                || !current.modules().iter().any(|module| module == "assets")
            {
                return Ok(false);
            }
            if !source_purchase_allowed(c, current, catalogue, clock, "assets.register").await? {
                return Ok(false);
            }
            let Some(source) = read_asset_source(c, company, &id).await? else {
                return Ok(false);
            };
            let record = source.data();
            Ok(source_scope_visible(
                current,
                record.branch_id.as_deref(),
                record.department_id.as_deref(),
            ))
        }
        "pms_record" => {
            if !current.has_permission("pms.read")
                || current.selection().workspace().department_id.is_some()
            {
                return Ok(false);
            }
            if !source_purchase_allowed(c, current, catalogue, clock, "pms.front-desk").await? {
                return Ok(false);
            }
            let Some(source) = read_pms_source(c, company, &id).await? else {
                return Ok(false);
            };
            let record = source.data();
            if !source_scope_visible(
                current,
                record.branch_id.as_deref(),
                record.department_id.as_deref(),
            ) {
                return Ok(false);
            }
            Ok(source
                .require_reader(current.user_id().as_str(), |permission| {
                    current.has_permission(permission)
                })
                .is_ok())
        }
        _ => Ok(false),
    }
}

async fn source_purchase_allowed<C: Clock>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    clock: &C,
    capability: &str,
) -> Result<bool, Error> {
    let mut reader = PgCompanyPurchaseReader::new(
        current.holding_id().clone(),
        current.selection().workspace().company_id.clone(),
        c,
        catalogue,
    );
    let inspection = reader
        .inspect(
            &PurchaseRequest {
                capabilities: vec![capability.into()],
                purpose: CapabilityPurpose::History,
                mode: PackageEnforcementMode::Enforced,
            },
            clock.now(),
        )
        .await?;
    Ok(inspection.require_allowed().is_ok())
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SUPPORT_SCOPE_REQUIRED",
        "Use the current Company.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_TICKET_NOT_FOUND",
        "Ticket not found in this scope.",
    )
}

fn ticket_not_found() -> BusinessError {
    not_found()
}

fn evidence_ticket_not_found(support_read: bool) -> BusinessError {
    BusinessError::new(
        if support_read {
            FailureKind::NotFound
        } else {
            FailureKind::Forbidden
        },
        "SUPPORT_TICKET_NOT_FOUND",
        "Ticket not found in this scope.",
    )
}

fn incident_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_INCIDENT_NOT_FOUND",
        "Incident is not available in this scope.",
    )
}

fn session_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_SESSION_NOT_FOUND",
        "Support session not found in this scope.",
    )
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn capability_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SUPPORT_CAPABILITY_REQUIRED",
        "An active customer order context capability is required.",
    )
}

fn invalid_read() -> BusinessError {
    BusinessError::invalid(
        "SUPPORT_READ_INVALID",
        "The retained Support read is not valid.",
    )
}

/// Files rollback keeps frozen, clean evidence readable while every mutation
/// stays closed. Mirrors `attachmentsV2ReadOnly()`.
fn attachments_read_only() -> bool {
    erpx_files_server::public::attachment_features::attachments_v2_read_only()
}

pub fn ticket_workspace_item(row: &SupportTicketWorkspaceRow) -> Value {
    json!({
        "id": row.id,
        "title": row.title,
        "issue": row.issue,
        "status": row.status,
        "due_date": row.due_date,
        "owner_id": row.owner_id,
        "owner_name": row.owner_name,
        "customer_name": row.customer_name,
        "order_number": row.order_number,
        "resolution": row.resolution,
        "version": row.version,
        "updated_at": row.updated_at,
        "source_kind": row.source_kind,
        "source_record_json": row.source_record_json,
    })
}

pub fn order_selector(
    order_id: Option<String>,
    alias: Option<String>,
) -> Result<Option<String>, BusinessError> {
    let order_id = order_id.filter(|value| !value.is_empty());
    let alias = alias.filter(|value| !value.is_empty());
    let value = match (order_id, alias) {
        (Some(_), Some(_)) => return Err(selector_invalid()),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    };
    match value {
        Some(value) if value.len() > 180 || value.chars().any(char::is_control) => {
            Err(selector_invalid())
        }
        value => Ok(value),
    }
}

fn history_selector(id: &str, code: &'static str) -> Result<(), BusinessError> {
    if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Err(BusinessError::invalid(
            code,
            "Use the current Support event selector.",
        ));
    }
    Ok(())
}

fn selector_invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPORT_READ_SELECTOR_INVALID",
        "Use the current Support record selector.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> SupportTicketWorkspaceRow {
        SupportTicketWorkspaceRow {
            id: "ticket-1".into(),
            title: "Printer offline".into(),
            status: "open".into(),
            due_date: Some("2026-11-10".into()),
            owner_id: Some("agent-1".into()),
            version: 3,
            updated_at: 42,
            source_kind: "sales_order".into(),
            source_record_json: None,
            issue: Some("Printer is offline".into()),
            resolution: Some("Replaced the cable".into()),
            owner_name: Some("Agent One".into()),
            customer_name: Some("Acme".into()),
            order_number: Some("SO-1".into()),
        }
    }

    #[test]
    fn ticket_workspace_item_carries_every_server_field() {
        let item = ticket_workspace_item(&row());
        for key in [
            "id",
            "title",
            "issue",
            "status",
            "due_date",
            "owner_id",
            "owner_name",
            "customer_name",
            "order_number",
            "resolution",
            "version",
            "updated_at",
            "source_kind",
            "source_record_json",
        ] {
            assert!(item.get(key).is_some(), "{key}");
        }
        assert_eq!(item["id"], "ticket-1");
        assert_eq!(item["title"], "Printer offline");
        assert_eq!(item["issue"], "Printer is offline");
        assert_eq!(item["status"], "open");
        assert_eq!(item["due_date"], "2026-11-10");
        assert_eq!(item["owner_id"], "agent-1");
        assert_eq!(item["owner_name"], "Agent One");
        assert_eq!(item["customer_name"], "Acme");
        assert_eq!(item["order_number"], "SO-1");
        assert_eq!(item["resolution"], "Replaced the cable");
        assert_eq!(item["version"], 3);
        assert_eq!(item["updated_at"], 42);
        assert_eq!(item["source_kind"], "sales_order");
        assert_eq!(item["source_record_json"], Value::Null);
    }

    #[test]
    fn ticket_workspace_item_keeps_absent_fields_null() {
        let mut row = row();
        row.issue = None;
        row.resolution = None;
        row.owner_name = None;
        row.customer_name = None;
        row.order_number = None;
        let item = ticket_workspace_item(&row);
        for key in [
            "issue",
            "resolution",
            "owner_name",
            "customer_name",
            "order_number",
        ] {
            assert_eq!(item[key], Value::Null, "{key}");
        }
    }

    #[test]
    fn order_selector_accepts_either_spelling() {
        assert_eq!(
            order_selector(Some("order-9".into()), None).unwrap(),
            Some("order-9".into())
        );
        assert_eq!(
            order_selector(None, Some("order-9".into())).unwrap(),
            Some("order-9".into())
        );
        assert_eq!(order_selector(None, None).unwrap(), None);
        assert_eq!(
            order_selector(Some(String::new()), Some("order-9".into())).unwrap(),
            Some("order-9".into())
        );
        assert_eq!(
            order_selector(Some("order-9".into()), Some(String::new())).unwrap(),
            Some("order-9".into())
        );
        assert_eq!(order_selector(Some(String::new()), None).unwrap(), None);
    }

    #[test]
    fn history_selector_bounds_typed_identifiers() {
        assert!(history_selector("ticket-1", "SUPPORT_TICKET_HISTORY_ID_INVALID").is_ok());
        assert!(history_selector(&"ก".repeat(200), "SUPPORT_TICKET_HISTORY_ID_INVALID").is_ok());
        for value in ["", &"a".repeat(201), "ticket\u{1}"] {
            let error = history_selector(value, "SUPPORT_TICKET_HISTORY_ID_INVALID").unwrap_err();
            assert_eq!(error.code, "SUPPORT_TICKET_HISTORY_ID_INVALID");
            let error =
                history_selector(value, "SUPPORT_INCIDENT_HISTORY_ID_INVALID").unwrap_err();
            assert_eq!(error.code, "SUPPORT_INCIDENT_HISTORY_ID_INVALID");
        }
    }

    #[test]
    fn order_selector_rejects_duplicate_spellings() {
        for (order_id, alias) in [("order-9", "order-9"), ("order-9", "order-10")] {
            let error =
                order_selector(Some(order_id.into()), Some(alias.into())).unwrap_err();
            assert_eq!(error.code, "SUPPORT_READ_SELECTOR_INVALID");
        }
    }

    #[test]
    fn order_selector_rejects_unbounded_values() {
        let long = "a".repeat(181);
        for result in [
            order_selector(Some(long.clone()), None),
            order_selector(None, Some(long)),
            order_selector(Some("order\u{1}".into()), None),
            order_selector(None, Some("order\u{1}".into())),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error.code, "SUPPORT_READ_SELECTOR_INVALID");
        }
    }
}
