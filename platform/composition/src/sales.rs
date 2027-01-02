//! Native Sales read and price-list command assembly. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! document list and price-list lifecycle facts.
use crate::business_http::BusinessScopeSlugs;
use crate::crm_work::{CrmWorkPurchase, dedup_ids, scope_actor};
use erpx_commerce_server::public::other_flow_work::{
    CommerceOtherFlowWorkActor, read_order_other_flow_work_rows_pg,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_crm_server::public::activity_workspace::ActivityActor;
use erpx_crm_server::public::crm_work::{
    CrmWorkFilterContext, CrmWorkFilterPort, CrmWorkPurchasePort, PgCrmWork, PgCrmWorkFilter,
    crm_work, filter_crm_work_entries,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
};
use erpx_sales_server::public::customer_followup_work::{
    CustomerFollowupWorkRead, FollowupActor, PgCustomerFollowupWork, customer_followup_work,
};
use erpx_sales_server::public::sales_documents::{
    PgSalesDocumentRead, SalesDocumentKind, SalesDocumentReadActor, sales_documents,
};
use erpx_sales_server::public::sales_documents_http::{
    SalesDocumentsHttpBackend, SalesDocumentsHttpFuture, SalesDocumentsHttpRequest,
    SalesDocumentsHttpResponse,
};
use erpx_sales_server::public::sales_price_lists::{
    PgPriceLists, PriceListActor, create_price_list, decide_price_list, update_price_list,
};
use erpx_sales_server::public::sales_price_lists_http::{
    PriceListHttpBackend, PriceListHttpCommand, PriceListHttpFuture, PriceListHttpRequest,
    PriceListHttpResponse,
};
use erpx_sales_server::public::sales_today::{
    CrmItem, OrderFlow, OrderRow, SalesTodayAccess, SalesTodayQuery, SalesTodaySources,
    SalesTodaySourcesFuture, SalesTodayWorkItem, can_create_followup, crm_item, order_item,
    sales_today,
};
use erpx_sales_server::public::sales_today_http::{
    SalesTodayHttpBackend, SalesTodayHttpFuture, SalesTodayHttpRequest, SalesTodayHttpResponse,
};
use erpx_workflow_server::public::flow_resolution::{
    FlowResolutionActor, FlowResolutionRef, PgEnrichedFlowRouting, PgOrderFlowResolver,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SALES_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SALES_UNAVAILABLE",
        "The Sales workspace is unavailable.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid("SALES_REQUEST_INVALID", "The Sales request is invalid.")
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct SalesSources;

impl HoldingWorkSourcePreparation for SalesSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct SalesConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl SalesConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn sales_document_actor(
    current: &AuthorizedWorkContext,
) -> Result<SalesDocumentReadActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(SalesDocumentReadActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

fn price_list_actor(current: &AuthorizedWorkContext) -> Result<PriceListActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(PriceListActor {
        user_id: current.user_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

fn package_mode() -> PackageEnforcementMode {
    match std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned())
        .as_str()
    {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        _ => PackageEnforcementMode::Enforced,
    }
}

fn sales_today_actor(current: &AuthorizedWorkContext) -> FollowupActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    FollowupActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        session_id: Some(current.session_id().as_str().to_owned()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
    }
}

struct SalesTodayPgSources<'c> {
    connection: &'c mut PgConnection,
    actor: FollowupActor,
    mode: PackageEnforcementMode,
    now: erpx_platform_shared_server::public::TimestampMillis,
    holding: HoldingId,
    company: CompanyId,
    crm_actor: ActivityActor,
    crm_filter: CrmWorkFilterContext,
    flow_actor: FlowResolutionActor,
}

impl SalesTodaySources for SalesTodayPgSources<'_> {
    fn crm_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>> {
        Box::pin(async move {
            if !self.crm_actor.has_read {
                return Ok(Vec::new());
            }
            sqlx::query("SAVEPOINT sales_today_crm")
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let staged: Result<Vec<SalesTodayWorkItem>, BusinessError> = async {
            let purchase = {
                let mut port = CrmWorkPurchase::new(
                    &mut *self.connection,
                    self.holding.clone(),
                    self.company.clone(),
                    self.now,
                );
                port.purchase(&self.crm_actor).await?
            };
            let entries = {
                let mut read = PgCrmWork::new(&mut *self.connection);
                crm_work(&mut read, &self.crm_actor, purchase.as_ref()).await?
            };
            let entries = match &purchase {
                Some(purchase) => {
                    if entries.is_empty() {
                        return Ok(Vec::new());
                    }
                    let ids = dedup_ids(&entries);
                    let visible = {
                        let mut filter_port = PgCrmWorkFilter::new(&mut *self.connection);
                        filter_port
                            .visible(&self.crm_actor, &self.crm_filter, &ids)
                            .await?
                    };
                    filter_crm_work_entries(entries, &visible, purchase.settle_existing)
                }
                None => entries,
            };
            Ok(entries
                .into_iter()
                .map(|entry| {
                    crm_item(&CrmItem {
                        id: entry.id,
                        kind: entry.kind.to_owned(),
                        title: entry.title,
                        detail: entry.detail,
                        href: entry.href,
                        status: entry.status,
                        queue: entry.queue.to_owned(),
                        responsible_queue: entry.responsible_queue,
                        next_action: entry.next_action,
                        due_at: entry.due_at,
                        blocker: entry.blocker,
                        updated_at: entry.updated_at,
                        relationships: entry
                            .relationships
                            .into_iter()
                            .map(|relation| relation.to_owned())
                            .collect(),
                    })
                })
                .collect())
            }
            .await;
            match staged {
                Ok(entries) => {
                    sqlx::query("RELEASE SAVEPOINT sales_today_crm")
                        .execute(&mut *self.connection)
                        .await
                        .map_err(|_| unavailable())?;
                    Ok(entries)
                }
                Err(error) => {
                    let _ = sqlx::query("ROLLBACK TO SAVEPOINT sales_today_crm")
                        .execute(&mut *self.connection)
                        .await;
                    let _ = sqlx::query("RELEASE SAVEPOINT sales_today_crm")
                        .execute(&mut *self.connection)
                        .await;
                    Err(error)
                }
            }
        })
    }

    fn followup_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>> {
        Box::pin(async move {
            let mut pg = PgCustomerFollowupWork::new(self.connection, self.mode);
            let items = customer_followup_work(&mut pg, &self.actor, self.mode, self.now).await?;
            Ok(items
                .into_iter()
                .map(|item| {
                    let shown = item.presentation;
                    SalesTodayWorkItem {
                        id: shown.id,
                        work_type: shown.work_type.to_owned(),
                        title: shown.title,
                        detail: shown.detail,
                        href: shown.href,
                        status: shown.status,
                        queue: shown.queue.to_owned(),
                        responsible_queue: Some(shown.responsible_queue),
                        next_action: Some(shown.next_action),
                        due_at: shown.due_at,
                        blocker: shown.blocker.map(|blocker| blocker.to_owned()),
                        updated_at: shown.updated_at,
                        relationships: shown
                            .relationships
                            .into_iter()
                            .map(|relation| relation.to_owned())
                            .collect(),
                    }
                })
                .collect())
        })
    }

    fn order_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>> {
        Box::pin(async move {
            let commerce_actor = CommerceOtherFlowWorkActor {
                company_id: self.company.as_str().to_owned(),
                branch_id: self.actor.branch_id.clone(),
                department_id: self.actor.department_id.clone(),
                has_commerce_read: self.flow_actor.has_commerce_read,
            };
            let rows = read_order_other_flow_work_rows_pg(&mut *self.connection, &commerce_actor)
                .await
                .map_err(business)?;
            let refs: Vec<FlowResolutionRef> = rows
                .iter()
                .map(|row| FlowResolutionRef {
                    flow_kind: "order".to_owned(),
                    id: row.id.clone(),
                })
                .collect();
            let routing = PgEnrichedFlowRouting::new(PgOrderFlowResolver::new(
                crate::work_probe::OrderFlowGuard {
                    holding: self.holding.clone(),
                },
                crate::work_probe::OrderFlowFactsAdapter,
            ));
            let facts = routing
                .resolve_enriched_batch(&mut *self.connection, &self.flow_actor, &refs, self.now)
                .await
                .map_err(business)?;
            let mut items = Vec::with_capacity(rows.len());
            for (row, fact) in rows.into_iter().zip(facts) {
                let Some(fact) = fact else {
                    return Err(unavailable());
                };
                items.push(order_item(
                    &OrderRow {
                        id: row.id,
                        number: row.title,
                        customer_name: row.customer_name,
                        kind: row.kind,
                        state: row.state,
                        due_date: row.due_date,
                        updated_at: row.updated_at,
                        created_by: row.created_by,
                    },
                    &OrderFlow {
                        can_act: fact.can_act,
                        current_action: fact.current_action,
                        current_team_name: fact.current_team_name,
                        blocker: fact.blocker,
                    },
                    &self.actor.user_id,
                ));
            }
            Ok(items)
        })
    }

    fn followup_ids<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> SalesTodaySourcesFuture<'a, Vec<String>> {
        Box::pin(async move {
            let mut pg = PgCustomerFollowupWork::new(self.connection, self.mode);
            pg.followup_ids(&self.actor, order_id).await
        })
    }
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct SalesDocumentsRequest {
    pub kind: String,
    pub search: String,
    pub status: Option<String>,
    pub cursor: Option<String>,
}

pub struct SalesService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: SalesConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> SalesService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: SalesConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access_documents() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("sales".into()),
            destination: "sales".into(),
            api: true,
        }
    }

    fn access_price_lists() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("sales".into()),
            destination: "sales".into(),
            api: true,
        }
    }

    fn input_documents<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    fn input_price_lists<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = true;
            Ok(request)
        }
    }

    pub async fn documents<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request: SalesDocumentsRequest,
    ) -> Result<SalesDocumentsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let SalesDocumentsRequest {
            kind,
            search,
            status,
            cursor,
        } = request;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let kind_for_closure = kind.clone();
        let search_for_closure = search.clone();
        let status_for_closure = status.clone();
        let cursor_for_closure = cursor.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input_documents(input),
                Self::access_documents(),
                SalesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind_for_closure.clone();
                    let search = search_for_closure.clone();
                    let status = status_for_closure.clone();
                    let cursor = cursor_for_closure.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = sales_document_actor(current)?;
                        let kind = SalesDocumentKind::parse(&kind)?;
                        let now = clock.now();
                        let mut repository = PgSalesDocumentRead::new(connection);
                        let page = sales_documents(
                            &actor,
                            &mut repository,
                            kind,
                            &search,
                            status.as_deref(),
                            cursor.as_deref(),
                            now,
                        )
                        .await?;
                        let data = serde_json::to_value(page).map_err(|_| unavailable())?;
                        Ok(SalesDocumentsHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn price_list<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: PriceListHttpCommand,
    ) -> Result<PriceListHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let command_for_closure = command.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input_price_lists(input),
                Self::access_price_lists(),
                SalesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command_for_closure.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = price_list_actor(current)?;
                        let now = clock.now();
                        let mut repository = PgPriceLists::new(connection);
                        let receipt = match command {
                            PriceListHttpCommand::Create {
                                idempotency_key,
                                input,
                            } => {
                                let key = CommandKey::new(&idempotency_key)
                                    .map_err(|_| request_invalid())?;
                                create_price_list(&actor, input, &key, &mut repository, now).await?
                            }
                            PriceListHttpCommand::Update {
                                price_list_id,
                                idempotency_key,
                                input,
                            } => {
                                let key = CommandKey::new(&idempotency_key)
                                    .map_err(|_| request_invalid())?;
                                update_price_list(
                                    &actor,
                                    &price_list_id,
                                    input,
                                    &key,
                                    &mut repository,
                                    now,
                                )
                                .await?
                            }
                            PriceListHttpCommand::Decide {
                                price_list_id,
                                idempotency_key,
                                input,
                            } => {
                                let key = CommandKey::new(&idempotency_key)
                                    .map_err(|_| request_invalid())?;
                                decide_price_list(
                                    &actor,
                                    &price_list_id,
                                    input,
                                    &key,
                                    &mut repository,
                                    now,
                                )
                                .await?
                            }
                        };
                        Ok(PriceListHttpResponse {
                            data: receipt.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn today<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: SalesTodayQuery,
    ) -> Result<SalesTodayHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let query_for_closure = query.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input_documents(input),
                Self::access_documents(),
                SalesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let query = query_for_closure.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let now = clock.now();
                        let modules = current.modules();
                        let access = SalesTodayAccess {
                            pipeline: modules.iter().any(|module| module == "crm"),
                            documents: modules.iter().any(|module| module == "sales"),
                        };
                        let mode = package_mode();
                        let actor = sales_today_actor(current);
                        let purchases = {
                            let mut pg =
                                PgCustomerFollowupWork::new(&mut *connection, mode);
                            pg.purchase_accesses(&actor, now).await?
                        };
                        let can_sell = can_create_followup(
                            current.has_permission("commerce.sales"),
                            purchases.as_ref(),
                        );
                        let mut sources = SalesTodayPgSources {
                            connection,
                            actor,
                            mode,
                            now,
                            holding,
                            company,
                            crm_actor: scope_actor(current),
                            crm_filter: CrmWorkFilterContext {
                                assignment_id: current
                                    .selection()
                                    .assignment()
                                    .id
                                    .as_str()
                                    .to_owned(),
                                role: current.selection().assignment().role.clone(),
                                can_pms_read: current.has_permission("pms.read"),
                            },
                            flow_actor: crate::work_probe::flow_resolution_actor(current),
                        };
                        let view =
                            sales_today(&mut sources, access, can_sell, &query, now.get()).await?;
                        Ok(SalesTodayHttpResponse {
                            data: view.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct SalesBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<SalesService<C>>,
}

impl<C: Clock + Send + Sync + 'static> SalesBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<SalesService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            CapturedHoldingMutation::capture(headers, branch, department),
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> SalesDocumentsHttpBackend for SalesBackend<C> {
    fn read<'a>(
        &'a self,
        request: SalesDocumentsHttpRequest<'a>,
    ) -> SalesDocumentsHttpFuture<'a, SalesDocumentsHttpResponse> {
        Box::pin(async move {
            let (proof, captured) = self.context(request.headers)?;
            let company = self.service.company().clone();
            let kind = request.kind.to_owned();
            let search = request.search.to_owned();
            let status = request.status.map(str::to_owned);
            let cursor = request.cursor.map(str::to_owned);
            self.service
                .documents(
                    request.host,
                    proof,
                    move || captured.resolve_read(company.clone()),
                    SalesDocumentsRequest {
                        kind,
                        search,
                        status,
                        cursor,
                    },
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PriceListHttpBackend for SalesBackend<C> {
    fn execute<'a>(
        &'a self,
        request: PriceListHttpRequest<'a>,
    ) -> PriceListHttpFuture<'a, PriceListHttpResponse> {
        Box::pin(async move {
            let (proof, captured) = self.context(request.headers)?;
            let command = request.command.clone();
            self.service
                .price_list(request.host, proof, move || captured.resolve(), command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> SalesTodayHttpBackend for SalesBackend<C> {
    fn read<'a>(
        &'a self,
        request: SalesTodayHttpRequest<'a>,
    ) -> SalesTodayHttpFuture<'a, SalesTodayHttpResponse> {
        Box::pin(async move {
            let (proof, captured) = self.context(request.headers)?;
            let company = self.service.company().clone();
            let query = request.query.clone();
            self.service
                .today(
                    request.host,
                    proof,
                    move || captured.resolve_read(company.clone()),
                    query,
                )
                .await
                .map_err(business)
        })
    }
}
