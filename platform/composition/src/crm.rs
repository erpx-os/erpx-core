//! Native CRM pipeline read assembly. Current Account/Holding authority remains
//! with the selected coordinator; owner ports supply the bounded pipeline,
//! staff and customer labels and package entitlement facts.
use crate::business_http::BusinessScopeSlugs;
use crate::service_company_ownership::ServiceCompanyOwnership;
use erpx_collaboration_server::public::crm_activity_notification::{
    CrmActivityNotificationFacts, CrmLeadNotificationFacts, PgCrmActivityNotificationSource,
    PgCrmLeadNotificationSource, RetainedCrmActivityNotification, RetainedCrmLeadNotification,
    lock_crm_activity_notifications, prepare_crm_activity_notification,
    prepare_crm_lead_notification,
};
use erpx_commerce_server::public::order::{
    CommerceOrderActor, CommerceOrderReadRepository, PgCommerceOrders, SalesOrderRow,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseInspection, PurchaseRequest, PurchaseWitness, current_package_catalogue,
    lock_commercial_authority_sources,
};
use erpx_crm_server::public::activities_http::{
    CrmActivityCommandHttpBackend, CrmActivityCommandHttpRequest, CrmActivityCommandHttpTarget,
};
use erpx_crm_server::public::activities_native::{
    ActivityActor, ActivityChangeInput, ActivityChangePlan, ActivityCreateInput,
    ActivityCreatePlan, ActivityFacts, InsertActivityArgs, PgCrmActivityCommands,
    PreparedCrmActivityReassign, RetainedCrmActivityReassign, UpdateActivityArgs,
    create_record_id, require_lead_open, validate_change,
    validate_create,
};
use erpx_crm_server::public::activity_source::{
    CrmReviewedAccountLinkRequest, CurrentCrmReviewedAccountLink,
    inspect_crm_reviewed_account_link, lock_crm_activity_sources,
    lock_crm_reviewed_account_link_sources,
};
use erpx_crm_server::public::commands_http::{CommandHttpFuture, CrmCommandHttpReply};
use erpx_crm_server::public::leads_http::{
    CrmLeadCommandHttpBackend, CrmLeadCommandHttpFuture, CrmLeadCommandHttpRequest,
};
use erpx_crm_server::public::leads_native::{
    ChangedCrmLeadFacts, ChangedCrmOpportunityFacts, CrmQualificationArgs, LeadActor,
    LeadChangeInput, LeadChangeReceipt,
    OpportunityChangeInput, OpportunityChangeReceipt, OwnedCrmQualificationRetention,
    PgCrmLeadCommands, PreparedLeadChange, PreparedOpportunityChange, QualifiedCrmLeadFacts,
    RetainedCrmLeadChange, RetainedCrmOpportunityChange, apply_crm_qualification_retained,
    lead_operation, native_lead_action, native_opportunity_action, not_native,
    opportunity_operation,
};
use erpx_crm_server::public::pipeline::{
    CrmPipelineActor, CrmPipelineCustomerDirectory, CrmPipelineEntitlement,
    CrmPipelineEntitlementPort, CrmPipelinePage, CrmPipelinePeopleDirectory, CrmPipelineQuery,
    PgCrmPipelineRead, crm_pipeline,
};
use erpx_crm_server::public::pipeline_http::{
    CrmPipelineHttpBackend, CrmPipelineHttpCloseRequest, CrmPipelineHttpFuture,
    CrmPipelineHttpReadRequest, CrmPipelineHttpResponse,
};
use erpx_finance_server::public::field_service_customer::{
    lock_field_service_customer_sources, read_current_field_service_customer,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_sales_server::public::sales_recipient::{
    CurrentSalesRecipient, SalesRecipientRequest, SalesRecipientSourceLocks,
    inspect_sales_recipient, prepare_sales_recipient_sources,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    IdentifierSource, RecordId, TimestampMillis,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandJson, CommandOutcome, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_UNAVAILABLE",
        "The CRM pipeline is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Development package switch, identical to the retained TypeScript reader.
/// Invalid values and non-local enforcement fail closed; disabled keeps the
/// read unguarded exactly as the retired TypeScript wrapper did.
fn purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

#[derive(Clone, Copy)]
struct CrmSources;

impl HoldingWorkSourcePreparation for CrmSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c)
                .await
                .map_err(business)?;
            sqlx::query("LOCK TABLE public.hr_people,public.finance_parties IN SHARE MODE")
                .execute(&mut *c)
                .await?;
            Ok(())
        })
    }
}

/// Current Commercial `sales.crm` entitlement from a real purchase inspection.
/// Enforcement is an explicit composition policy fact; the acquisition flags
/// and the non-empty revision come from the current Company purchase decision.
async fn crm_entitlement(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    now: TimestampMillis,
) -> Result<CrmPipelineEntitlement, Error> {
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
    let request = |purpose| PurchaseRequest {
        capabilities: vec!["sales.crm".into()],
        purpose,
        mode: PackageEnforcementMode::Enforced,
    };
    let history = reader
        .inspect(&request(CapabilityPurpose::History), now)
        .await
        .map_err(business)?;
    let new_work = reader
        .inspect(&request(CapabilityPurpose::NewWork), now)
        .await
        .map_err(business)?;
    let settle = reader
        .inspect(&request(CapabilityPurpose::SettleExisting), now)
        .await
        .map_err(business)?;
    let allowed = |inspection: &PurchaseInspection| {
        inspection
            .access
            .iter()
            .find(|access| access.capability == "sales.crm")
            .is_some_and(|access| access.allowed_by_mode)
    };
    Ok(CrmPipelineEntitlement {
        enforced: true,
        history_allowed: allowed(&history),
        new_work: allowed(&new_work),
        settle_existing: allowed(&settle),
        revision: history.revision.clone(),
    })
}

/// Current People staff labels keyed by user id. Presentation only: a label
/// grants no assignment or command authority.
async fn crm_people_directory(
    connection: &mut PgConnection,
    company: &str,
) -> Result<BTreeMap<String, String>, Error> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT user_id,legal_name FROM public.hr_people WHERE company_id=$1 \
         AND user_id IS NOT NULL AND legal_name IS NOT NULL AND btrim(legal_name)<>'' \
         AND status='active' AND merged_into_id IS NULL ORDER BY user_id LIMIT 2000",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Current Finance customer labels keyed by party id. Presentation only.
async fn crm_customer_directory(
    connection: &mut PgConnection,
    company: &str,
) -> Result<BTreeMap<String, String>, Error> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id,name FROM public.finance_parties WHERE company_id=$1 \
         AND name IS NOT NULL AND btrim(name)<>'' ORDER BY id LIMIT 2000",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows.into_iter().collect())
}

struct CrmPeopleDirectoryImpl(BTreeMap<String, String>);

impl CrmPipelinePeopleDirectory for CrmPeopleDirectoryImpl {
    type Error = BusinessError;

    fn names<'a>(
        &'a mut self,
        _company_id: &'a str,
        user_ids: &'a [String],
    ) -> erpx_crm_server::public::pipeline::CrmPipelineFuture<
        'a,
        BTreeMap<String, String>,
        Self::Error,
    > {
        let names = self.0.clone();
        Box::pin(async move {
            Ok(user_ids
                .iter()
                .filter_map(|id| names.get(id).map(|name| (id.clone(), name.clone())))
                .collect())
        })
    }
}

struct CrmCustomerDirectoryImpl(BTreeMap<String, String>);

impl CrmPipelineCustomerDirectory for CrmCustomerDirectoryImpl {
    type Error = BusinessError;

    fn names<'a>(
        &'a mut self,
        _company_id: &'a str,
        customer_ids: &'a [String],
    ) -> erpx_crm_server::public::pipeline::CrmPipelineFuture<
        'a,
        BTreeMap<String, String>,
        Self::Error,
    > {
        let names = self.0.clone();
        Box::pin(async move {
            Ok(customer_ids
                .iter()
                .filter_map(|id| names.get(id).map(|name| (id.clone(), name.clone())))
                .collect())
        })
    }
}

struct CrmEntitlementImpl(CrmPipelineEntitlement);

impl CrmPipelineEntitlementPort for CrmEntitlementImpl {
    type Error = BusinessError;

    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> erpx_crm_server::public::pipeline::CrmPipelineFuture<'a, CrmPipelineEntitlement, Self::Error>
    {
        let entitlement = self.0.clone();
        Box::pin(async move { Ok(entitlement) })
    }
}

#[derive(Clone)]
pub struct CrmConfiguration {
    holding: HoldingId,
    ownership: ServiceCompanyOwnership,
    companies: Arc<BTreeSet<CompanyId>>,
}

impl CrmConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            ownership: ServiceCompanyOwnership::Fixed(company.clone()),
            companies: Arc::new(BTreeSet::from([company])),
        }
    }

    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            holding,
            ownership: ServiceCompanyOwnership::RegisteredHolding,
            companies: Arc::new(companies),
        }
    }

    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }

    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        &self.companies
    }

    pub fn company(&self) -> Option<&CompanyId> {
        (self.companies.len() == 1)
            .then(|| self.companies.first())
            .flatten()
    }

    pub fn allows(&self, holding: &HoldingId, company: &CompanyId) -> bool {
        &self.holding == holding
            && self.companies.contains(company)
            && match &self.ownership {
                ServiceCompanyOwnership::Fixed(expected) => expected == company,
                ServiceCompanyOwnership::RegisteredHolding => true,
            }
    }

    pub(crate) fn resolve_read(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        let captured =
            CapturedHoldingMutation::capture(headers, branch.clone(), department.clone());
        if let Ok(request) = captured.resolve_rendered_read() {
            return if self.companies.contains(&request.company_id) {
                Ok(request)
            } else {
                Err(scope())
            };
        }
        let Some(company) = self.company() else {
            return Err(scope());
        };
        CapturedHoldingMutation::capture(headers, branch, department).resolve_read(company.clone())
    }

    pub(crate) fn verify_request(
        &self,
        request: &HoldingWorkspaceRequest,
    ) -> Result<(), BusinessError> {
        if !self.allows(&self.holding, &request.company_id) {
            return Err(scope());
        }
        if matches!(self.ownership, ServiceCompanyOwnership::RegisteredHolding)
            && self.company().is_none()
        {
            self.ownership
                .request(request.clone())
                .map_err(|_| scope())?;
        }
        Ok(())
    }

    pub(crate) fn resolve(
        &self,
        current: &AuthorizedWorkContext,
    ) -> Result<CompanyId, BusinessError> {
        if self.ownership.current(&self.holding, current).is_err()
            || !self.companies.contains(&current.selection().workspace().company_id)
        {
            return Err(scope());
        }
        Ok(current.selection().workspace().company_id.clone())
    }
}

fn crm_actor(current: &AuthorizedWorkContext) -> Result<CrmPipelineActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(CrmPipelineActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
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

pub struct CrmService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CrmConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CrmService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("crm".into()),
            destination: "crm".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        move || {
            let mut request = input()?;
            configuration.verify_request(&request)?;
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: CrmPipelineQuery,
    ) -> Result<CrmPipelineHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                CrmSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let query = query.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let company = configuration.resolve(current)?;
                        let holding = current.holding_id().clone();
                        current.require_permission("commerce.read")?;
                        let actor = crm_actor(current)?;
                        let now = clock.now();
                        let entitlement =
                            crm_entitlement(&mut *connection, &holding, &company, now).await?;
                        let people =
                            crm_people_directory(&mut *connection, company.as_str()).await?;
                        let customers =
                            crm_customer_directory(&mut *connection, company.as_str()).await?;
                        let mut repository = PgCrmPipelineRead::new(connection);
                        let mut people = CrmPeopleDirectoryImpl(people);
                        let mut customers = CrmCustomerDirectoryImpl(customers);
                        let mut entitlement = CrmEntitlementImpl(entitlement);
                        let page: CrmPipelinePage = crm_pipeline(
                            &actor,
                            &query,
                            &mut repository,
                            &mut people,
                            &mut customers,
                            &mut entitlement,
                            now,
                        )
                        .await?;
                        let data = serde_json::to_value(page).map_err(|_| unavailable())?;
                        Ok(CrmPipelineHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> CrmService<C> {
    /// Native lead case-event history. The owner read executes on the same
    /// serializable Holding unit after the current Account/IAM authority.
    pub async fn history(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        lead_id: String,
    ) -> Result<
        erpx_crm_server::public::crm_case_event_history::CrmCaseEventHistoryHttpResponse,
        Error,
    > {
        use erpx_crm_server::public::crm_case_event_history::{
            CrmHistoryActor, PgCrmCaseEventHistory, crm_case_event_history,
        };
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                CrmSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let lead_id = lead_id.clone();
                    Box::pin(async move {
                        let company = configuration.resolve(current)?;
                        current.require_permission("commerce.read")?;
                        let actor = CrmHistoryActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: company.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let mut repository = PgCrmCaseEventHistory::new(connection);
                        let rows = crm_case_event_history(
                            &actor,
                            &lead_id,
                            &mut repository,
                            clock.now(),
                        )
                        .await?;
                        let data = serde_json::to_value(rows).map_err(|_| unavailable())?;
                        Ok(
                            erpx_crm_server::public::crm_case_event_history::CrmCaseEventHistoryHttpResponse {
                                data,
                                context: context(current),
                            },
                        )
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_crm_server::public::sales_report_http::CrmSalesReportHttpBackend for CrmBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_crm_server::public::sales_report_http::CrmSalesReportHttpRequest<'a>,
    ) -> erpx_crm_server::public::sales_report_http::CrmSalesReportHttpFuture<'a> {
        use erpx_crm_server::public::sales_report::{SalesReportAccess, SalesReportScope, read_sales_report};
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let clock = self.service.clock.clone();
            let configuration = self.service.configuration.clone();
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                proof,
                self.service.input(move || Ok(selection)),
                CrmService::<C>::access(),
                CrmSources,
                move |connection, current| {
                    let (clock, configuration, query) = (clock.clone(), configuration.clone(), request.query.clone());
                    Box::pin(async move {
                        let workspace = current.selection().workspace();
                        let company = configuration.resolve(current)?;
                        let holding = current.holding_id().clone();
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let mut purchased = PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
                        let purchase = purchased.inspect(&PurchaseRequest {
                            capabilities: ["sales.crm", "sales.marketing", "sales.orders", "pms.reservations", "pms.guest-accounts", "finance.sales-posting", "finance.hotel-posting", "finance.accounting"].into_iter().map(str::to_owned).collect(),
                            purpose: CapabilityPurpose::History,
                            mode: PackageEnforcementMode::Enforced,
                        }, now).await.map_err(business)?;
                        let has = |capability| purchase.access.iter().any(|access| access.capability == capability && access.allowed_by_mode);
                        let crm = has("sales.crm");
                        let sales_orders = crm && has("sales.orders");
                        let marketing = current.require_permission("records.read").is_ok()
                            && current.modules().iter().any(|module| module == "marketing") && has("sales.marketing");
                        let hotel = current.require_permission("pms.read").is_ok() && has("pms.reservations");
                        let report = read_sales_report(connection, &SalesReportScope {
                            company_id: company.as_str().to_owned(),
                            branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
                            department_id: workspace.department_id.as_ref().map(|id| id.as_str().to_owned()),
                            sales_orders,
                            access: SalesReportAccess {
                                crm,
                                marketing,
                                hotel,
                                sales_revenue: sales_orders && has("finance.sales-posting"),
                                hotel_revenue: crm && hotel && has("pms.guest-accounts") && has("finance.hotel-posting"),
                                costs: marketing && current.require_permission("finance.read").is_ok() && has("finance.accounting"),
                                revision: purchase.revision.clone(),
                            },
                        }, query, now.get()).await?;
                        Ok(serde_json::json!({ "data": report.report, "options": report.options, "context": context(current) }))
                    })
                },
            ).await.map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_crm_server::public::crm_marketing_report_http::CrmMarketingReportBackend
    for CrmBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_crm_server::public::crm_marketing_report_http::CrmMarketingReportRequest<'a>,
    ) -> erpx_crm_server::public::crm_marketing_report_http::CrmMarketingReportFuture<
        'a,
        erpx_crm_server::public::crm_marketing_report_http::CrmMarketingReportPayload,
    > {
        use erpx_crm_server::public::crm_marketing_report_http::{
            CrmMarketingReportScope, read_crm_marketing_report,
        };
        use erpx_crm_server::public::sales_report::{SalesReportAccess, SalesReportScope};
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let clock = self.service.clock.clone();
            let configuration = self.service.configuration.clone();
            self.service
                .authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    self.service.input(move || Ok(selection)),
                    CrmService::<C>::access(),
                    CrmSources,
                    move |connection, current| {
                        let (clock, configuration, query) = (
                            clock.clone(),
                            configuration.clone(),
                            request.query.clone(),
                        );
                        Box::pin(async move {
                            let workspace = current.selection().workspace();
                            let company = configuration.resolve(current)?;
                            let holding = current.holding_id().clone();
                            let now = clock.now();
                            let mode = purchase_mode()?;
                            let (present, enforced) = match mode {
                                PackageEnforcementMode::Disabled => (false, false),
                                PackageEnforcementMode::Shadow => (true, false),
                                PackageEnforcementMode::Enforced => (true, true),
                            };
                            let catalogue = current_package_catalogue()?;
                            let mut purchased = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            );
                            let purchase = purchased
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: [
                                            "sales.crm",
                                            "sales.marketing",
                                            "sales.orders",
                                            "pms.reservations",
                                            "pms.guest-accounts",
                                            "finance.sales-posting",
                                            "finance.hotel-posting",
                                            "finance.accounting",
                                        ]
                                        .into_iter()
                                        .map(str::to_owned)
                                        .collect(),
                                        purpose: CapabilityPurpose::History,
                                        mode,
                                    },
                                    now,
                                )
                                .await
                                .map_err(business)?;
                            let has = |capability| {
                                purchase.access.iter().any(|access| {
                                    access.capability == capability && access.allowed_by_mode
                                })
                            };
                            let assignment = current.selection().assignment();
                            let (
                                crm,
                                marketing,
                                hotel,
                                sales_revenue,
                                hotel_revenue,
                                costs,
                                sales_orders,
                            ) = if mode == PackageEnforcementMode::Disabled {
                                (true, true, true, true, true, true, true)
                            } else {
                                let crm = has("sales.crm");
                                let sales_orders = crm && has("sales.orders");
                                let marketing = current.require_permission("records.read").is_ok()
                                    && current.modules().iter().any(|module| module == "marketing")
                                    && has("sales.marketing");
                                let hotel = current.require_permission("pms.read").is_ok()
                                    && has("pms.reservations");
                                (
                                    crm,
                                    marketing,
                                    hotel,
                                    sales_orders && has("finance.sales-posting"),
                                    crm && hotel
                                        && has("pms.guest-accounts")
                                        && has("finance.hotel-posting"),
                                    marketing
                                        && current.require_permission("finance.read").is_ok()
                                        && has("finance.accounting"),
                                    sales_orders,
                                )
                            };
                            let scope = CrmMarketingReportScope {
                                sales: SalesReportScope {
                                    company_id: company.as_str().to_owned(),
                                    branch_id: workspace
                                        .branch_id
                                        .as_ref()
                                        .map(|id| id.as_str().to_owned()),
                                    department_id: workspace
                                        .department_id
                                        .as_ref()
                                        .map(|id| id.as_str().to_owned()),
                                    sales_orders,
                                    access: SalesReportAccess {
                                        crm,
                                        marketing,
                                        hotel,
                                        sales_revenue,
                                        hotel_revenue,
                                        costs,
                                        revision: purchase.revision.clone(),
                                    },
                                },
                                present,
                                enforced,
                                assignment_id: assignment.id.as_str().to_owned(),
                                user_id: current.user_id().as_str().to_owned(),
                                role: assignment.role.clone(),
                                pms_read: current.require_permission("pms.read").is_ok(),
                                records_read: current.require_permission("records.read").is_ok(),
                                marketing_module: current
                                    .modules()
                                    .iter()
                                    .any(|module| module == "marketing"),
                            };
                            read_crm_marketing_report(connection, &scope, query, now.get()).await
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

pub struct CrmBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CrmService<C>>,
    commands: Arc<CrmCommandService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CrmBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CrmService<C>>,
    ) -> Self {
        let commands = Arc::new(CrmCommandService::new(
            service.authorizer.clone(),
            service.configuration.clone(),
            service.clock.clone(),
        ));
        Self {
            policy,
            scopes,
            service,
            commands,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            self.service
                .configuration
                .resolve_read(headers, branch, department)?,
        ))
    }
}

fn require_pipeline_close(
    lead_id: &str,
    command: &OpportunityChangeInput,
) -> Result<(), BusinessError> {
    if lead_id.is_empty() || command.expected_version < 1 || command.lead_version < 1 {
        return Err(command_request_invalid());
    }
    let extra_free = command.quote_id.is_none()
        && command.quote_version.is_none()
        && command.reservation_id.is_none()
        && command.property_id.is_none();
    match command.action.as_str() {
        "win" => {
            let sales_id = command.sales_id.as_deref().filter(|value| {
                !value.is_empty()
                    && value.chars().count() <= 200
                    && !value.chars().any(char::is_control)
            });
            if !extra_free
                || command.loss_reason.is_some()
                || sales_id.is_none()
                || command.sales_version.is_none_or(|value| value < 1)
            {
                return Err(command_request_invalid());
            }
        }
        "lose" => {
            if !extra_free
                || command.sales_id.is_some()
                || command.sales_version.is_some()
                || !command.loss_reason.as_deref().is_some_and(|value| {
                    matches!(
                        value,
                        "price" | "availability" | "competitor" | "timing" | "no_response" | "other"
                    )
                })
            {
                return Err(command_request_invalid());
            }
        }
        _ => return Err(command_request_invalid()),
    }
    Ok(())
}

impl<C: Clock + Send + Sync + 'static> CrmPipelineHttpBackend for CrmBackend<C> {
    fn read<'a>(
        &'a self,
        request: CrmPipelineHttpReadRequest<'a>,
    ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            if let Some(id) = request.lead_id {
                let detail = self.service
                    .workspace_detail(
                        request.host,
                        proof,
                        selection,
                        Some(id.to_owned()),
                        request.include_support,
                    )
                    .await
                    .map_err(business)?;
                return Ok(CrmPipelineHttpResponse {
                    data: detail.data,
                    context: detail.context,
                });
            }
            let query = request.query.clone();
            self.service
                .read(request.host, proof, move || Ok(selection), query)
                .await
                .map_err(business)
        })
    }

    fn close<'a>(
        &'a self,
        request: CrmPipelineHttpCloseRequest<'a>,
    ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = command_context(
                self.policy.as_ref(),
                self.scopes.as_ref(),
                &self.service.configuration,
                request.headers,
            )?;
            let company_id = selection.company_id.clone();
            selection.mutation = true;
            require_pipeline_close(request.lead_id, request.command)?;
            let expected_stage = match request.command.action.as_str() {
                "win" => "won",
                _ => "lost",
            };
            let version = request
                .command
                .expected_version
                .checked_add(1)
                .ok_or_else(command_changed)?;
            let lead_version = request
                .command
                .lead_version
                .checked_add(1)
                .ok_or_else(command_changed)?;
            let data = self
                .commands
                .change_opportunity(
                    request.host,
                    proof,
                    selection,
                    request.key.clone(),
                    request.lead_id.to_owned(),
                    request.command.clone(),
                )
                .await
                .map_err(business)?;
            if data.get("id").and_then(Value::as_str) != Some(request.lead_id)
                || data.get("version").and_then(Value::as_i64) != Some(version)
                || data.get("leadVersion").and_then(Value::as_i64) != Some(lead_version)
                || data.get("stage").and_then(Value::as_str) != Some(expected_stage)
            {
                return Err(command_changed());
            }
            Ok(CrmPipelineHttpResponse {
                data,
                context: serde_json::json!({"companyId": company_id.as_str()}),
            })
        })
    }
}

#[allow(dead_code)]
fn _router(
    targets: Vec<erpx_crm_server::public::pipeline_http::CrmPipelineHttpTarget>,
) -> Result<axum::Router, BusinessError> {
    erpx_crm_server::public::pipeline_http::crm_pipeline_http_router(targets)
}

// ---------------------------------------------------------------------------
// Native lead / opportunity commands
// ---------------------------------------------------------------------------

const CRM_LEAD_NOTICE: &str = "CRM handoff changed: review the source and next action";

fn command_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CRM_COMMAND_CHANGED",
        "The CRM command changed. Reload and review before submitting.",
    )
}

fn customer_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CRM_SOURCE_CHANGED",
        "The reviewed customer changed. Reload and review before submitting.",
    )
}

fn currency_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CRM_CURRENCY_REQUIRED",
        "Configure Company currency before forecasting opportunities.",
    )
}

fn recipient_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_RECIPIENT_REQUIRED",
        "The selected salesperson is not an eligible Sales recipient.",
    )
}

fn lead_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CRM_SOURCE_NOT_FOUND",
        "The original CRM source is unavailable in this workspace.",
    )
}

#[derive(Clone)]
pub enum CrmLeadCommand {
    Lead {
        key: CommandKey,
        lead_id: String,
        input: LeadChangeInput,
    },
    Opportunity {
        key: CommandKey,
        lead_id: String,
        input: OpportunityChangeInput,
    },
}

impl CrmLeadCommand {
    fn key(&self) -> &CommandKey {
        match self {
            Self::Lead { key, .. } | Self::Opportunity { key, .. } => key,
        }
    }
    fn lead_id(&self) -> &str {
        match self {
            Self::Lead { lead_id, .. } | Self::Opportunity { lead_id, .. } => lead_id,
        }
    }
    fn operation(&self) -> String {
        match self {
            Self::Lead { input, .. } => lead_operation(&input.action),
            Self::Opportunity { input, .. } => opportunity_operation(&input.action),
        }
    }
    fn purpose(&self) -> CapabilityPurpose {
        match self {
            Self::Lead { input, .. } => match input.action.as_str() {
                "qualify" | "reopen" => CapabilityPurpose::NewWork,
                _ => CapabilityPurpose::SettleExisting,
            },
            Self::Opportunity { input, .. } => match input.action.as_str() {
                "reopen" => CapabilityPurpose::NewWork,
                _ => CapabilityPurpose::SettleExisting,
            },
        }
    }
    fn extra_permission(&self) -> Option<&'static str> {
        match self {
            Self::Lead { input, .. } if matches!(input.action.as_str(), "reassign" | "reopen") => {
                Some("commerce.approve")
            }
            Self::Opportunity { input, .. } if input.action == "reopen" => Some("commerce.approve"),
            Self::Opportunity { input, .. } if input.action == "win-pms" => Some("pms.read"),
            _ => None,
        }
    }
    fn request(&self) -> Result<WorkflowRequest, BusinessError> {
        let input = match self {
            Self::Lead { input, .. } => CommandJson::from_serializable(input)?,
            Self::Opportunity { input, .. } => CommandJson::from_serializable(input)?,
        };
        Ok(WorkflowRequest {
            key: self.key().as_str().to_owned(),
            operation: self.operation(),
            record_id: self.lead_id().to_owned(),
            input,
        })
    }
}

fn actor_for(current: &AuthorizedWorkContext) -> Result<LeadActor, BusinessError> {
    let workspace = current.selection().workspace();
    Ok(LeadActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        can_read: current.has_permission("commerce.read"),
        can_sales: current.has_permission("commerce.sales"),
        can_manage: current.has_permission("commerce.approve"),
        can_pms: current.has_permission("pms.read"),
        can_support: current.has_permission("support.read"),
        same_person_ids: Vec::new(),
    })
}

fn require_lead_scope(
    current: &AuthorizedWorkContext,
    branch_id: &str,
    department_id: Option<&str>,
) -> Result<(), BusinessError> {
    let workspace = current.selection().workspace();
    if workspace
        .branch_id
        .as_ref()
        .is_some_and(|value| value.as_str() != branch_id)
        || workspace
            .department_id
            .as_ref()
            .is_some_and(|value| Some(value.as_str()) != department_id)
    {
        return Err(lead_scope_required());
    }
    Ok(())
}

fn commerce_actor(current: &AuthorizedWorkContext) -> CommerceOrderActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    CommerceOrderActor {
        user_id: current.user_id().clone(),
        person_user_ids: current.command_iam_metadata().person_user_ids.clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selection.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    }
}

async fn current_commerce_order(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    id: &str,
    now: i64,
) -> Result<SalesOrderRow, Error> {
    let actor = commerce_actor(current);
    let mut orders = PgCommerceOrders::new(c);
    if !orders
        .current_authority(&actor, false, false, TimestampMillis::new(now))
        .await?
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "CRM_COMMERCE_AUTHORITY_REQUIRED",
            "Your current role cannot read the linked Commerce document.",
        )
        .into());
    }
    orders.order(&actor, id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "CRM_SOURCE_NOT_FOUND",
            "The linked customer document is unavailable in this workspace.",
        )
        .into()
    })
}

#[allow(clippy::too_many_arguments)]
fn require_commerce_order(
    order: &SalesOrderRow,
    kind: &str,
    states: &[&str],
    customer: &str,
    branch: &str,
    department: Option<&str>,
    currency: &str,
    version: Option<i64>,
) -> Result<(), BusinessError> {
    if order.kind != kind
        || !states.contains(&order.state.as_str())
        || order.party_id != customer
        || order.branch_id.as_deref() != Some(branch)
        || order.department_id.as_deref() != department
        || order.currency != currency
        || version.is_some_and(|value| order.version != value)
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "CRM_SOURCE_CHANGED",
            "The linked customer document changed. Reload and review before submitting.",
        ));
    }
    Ok(())
}

/// Current PMS reservation witness for `win-pms`. It reads the authoritative
/// PMS reservation, property and reviewed guest-sharing rows in the caller's
/// transaction. The request selects only identifiers; state, guest, branch and
/// amount always come from owner data. It grants no permission or purchase.
struct CrmPmsReservationWitness {
    company_id: String,
    branch_id: String,
    contact_id: String,
    reservation_id: String,
    property_id: String,
    expected_minor: i64,
    image: String,
}

impl CrmPmsReservationWitness {
    async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        let current = pms_reservation_source(
            c,
            &self.company_id,
            &self.branch_id,
            &self.contact_id,
            &self.reservation_id,
            &self.property_id,
        )
        .await?;
        if current.map(|(image, _)| image) != Some(self.image.clone()) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "CRM_SOURCE_CHANGED",
                "The linked reservation changed. Reload and review before submitting.",
            )
            .into());
        }
        Ok(())
    }
}

async fn lock_crm_pms_reservation_sources(c: &mut PgConnection) -> Result<(), Error> {
    sqlx::query("LOCK TABLE public.pms_properties,public.pms_records IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    Ok(())
}

async fn pms_reservation_source(
    c: &mut PgConnection,
    company: &str,
    branch: &str,
    contact: &str,
    reservation: &str,
    property: &str,
) -> Result<Option<(String, i64)>, Error> {
    Ok(sqlx::query_as(
        "SELECT encode(sha256(convert_to(jsonb_build_array(r.id,r.property_id,r.data_json::jsonb->>'guestId',r.data_json::jsonb->>'state',r.version,p.id,p.company_id,p.branch_id,g.id,g.company_id,g.contact_id,g.sharing_state,g.version,COALESCE((SELECT SUM((price->>'net')::bigint) FROM public.pms_records s CROSS JOIN LATERAL jsonb_array_elements(s.data_json::jsonb->'prices') price WHERE s.kind='stay' AND s.property_id=p.id AND s.data_json::jsonb->>'reservationId'=r.id),0)::bigint)::text,'UTF8')),'hex') image,COALESCE((SELECT SUM((price->>'net')::bigint) FROM public.pms_records s CROSS JOIN LATERAL jsonb_array_elements(s.data_json::jsonb->'prices') price WHERE s.kind='stay' AND s.property_id=p.id AND s.data_json::jsonb->>'reservationId'=r.id),0)::bigint expected_minor FROM public.pms_records r JOIN public.pms_properties p ON p.id=r.property_id JOIN public.crm_guest_links g ON g.guest_id=r.data_json::jsonb->>'guestId' AND g.property_id=p.id AND g.company_id=p.company_id WHERE r.id=$1 AND r.kind='reservation' AND r.property_id=$2 AND r.data_json::jsonb->>'state'='confirmed' AND p.company_id=$3 AND p.branch_id=$4 AND g.sharing_state='granted' AND g.contact_id=$5",
    )
    .bind(reservation)
    .bind(property)
    .bind(company)
    .bind(branch)
    .bind(contact)
    .fetch_optional(&mut *c)
    .await?)
}

async fn inspect_crm_pms_reservation(
    c: &mut PgConnection,
    company: &str,
    branch: &str,
    lead_id: &str,
    reservation_id: &str,
    property_id: &str,
) -> Result<CrmPmsReservationWitness, Error> {
    let contact: Option<Option<String>> =
        sqlx::query_scalar("SELECT contact_id FROM public.crm_leads WHERE id=$1 AND company_id=$2")
            .bind(lead_id)
            .bind(company)
            .fetch_optional(&mut *c)
            .await?;
    let contact_id = contact.flatten().ok_or_else(|| {
        BusinessError::new(
            FailureKind::Conflict,
            "CRM_SOURCE_CHANGED",
            "The CRM contact source changed. Reload and review before submitting.",
        )
    })?;
    let source: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.pms_records r JOIN public.pms_properties p ON p.id=r.property_id WHERE r.id=$1 AND r.kind='reservation' AND r.property_id=$2 AND p.company_id=$3 AND p.branch_id=$4)",
    )
    .bind(reservation_id)
    .bind(property_id)
    .bind(company)
    .bind(branch)
    .fetch_one(&mut *c)
    .await?;
    if !source {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CRM_SOURCE_NOT_FOUND",
            "The linked PMS reservation is unavailable in this workspace.",
        )
        .into());
    }
    let (image, expected_minor) =
        pms_reservation_source(c, company, branch, &contact_id, reservation_id, property_id)
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Conflict,
                    "CRM_SOURCE_CHANGED",
                    "The linked reservation changed. Reload and review before submitting.",
                )
            })?;
    Ok(CrmPmsReservationWitness {
        company_id: company.to_owned(),
        branch_id: branch.to_owned(),
        contact_id,
        reservation_id: reservation_id.to_owned(),
        property_id: property_id.to_owned(),
        expected_minor,
        image,
    })
}

/// Current Commerce company currency for a qualification opportunity. It reads
/// the authoritative Commerce settings row in the caller's transaction and
/// never accepts a currency from the request.
async fn commerce_currency(c: &mut PgConnection, company: &str) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT currency FROM public.commerce_settings WHERE company_id=$1 FOR SHARE",
    )
    .bind(company)
    .fetch_optional(&mut *c)
    .await?)
}

struct Authority<'a, G> {
    current: &'a AuthorizedWorkContext,
    command: &'a CrmLeadCommand,
    mode: PackageEnforcementMode,
    clock: &'a G,
    catalogue: CommercialCatalogue,
    purchase: Option<PurchaseWitness>,
}

impl<G: Clock + Sync> Authority<'_, G> {
    fn bind(&self, request: &WorkflowRequest) -> Result<CommandActor, BusinessError> {
        self.current.require_permission("commerce.sales")?;
        if let Some(permission) = self.command.extra_permission() {
            self.current.require_permission(permission)?;
        }
        let expected = self.command.request()?;
        if !self.current.modules().iter().any(|module| module == "crm")
            || self.clock.now().get() >= self.current.expires_at()
            || request.key != expected.key
            || request.operation != expected.operation
            || request.record_id != expected.record_id
            || request.input.as_str() != expected.input.as_str()
        {
            return Err(command_changed());
        }
        crate::maintenance_parts::command_actor(self.current)
    }
}

impl<G: Clock + Sync> PgCommandAuthority for Authority<'_, G> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_commercial_authority_sources(c).await
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        Ok(self.bind(request)?)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        if &self.bind(request)? != actor {
            return Err(command_changed().into());
        }
        let now = self.clock.now();
        let mut purchases = PgCompanyPurchaseReader::new(
            self.current.holding_id().clone(),
            actor.company_id.clone(),
            c,
            &self.catalogue,
        );
        let purpose = match disposition {
            CommandDisposition::Execute => self.command.purpose(),
            CommandDisposition::Replay => CapabilityPurpose::History,
        };
        if let Some(witness) = &self.purchase {
            purchases
                .revalidate(witness, now)
                .await?
                .require_allowed()?;
        } else {
            self.purchase = Some(
                purchases
                    .inspect(
                        &PurchaseRequest {
                            capabilities: vec!["sales.crm".into()],
                            purpose,
                            mode: self.mode,
                        },
                        now,
                    )
                    .await?
                    .require_allowed()?
                    .clone(),
            );
        }
        Ok(())
    }
}

struct LeadNotificationSource {
    facts: CrmLeadNotificationFacts,
}

impl PgCrmLeadNotificationSource for LeadNotificationSource {
    fn facts(&self) -> &CrmLeadNotificationFacts {
        &self.facts
    }
    async fn require_before(&self, c: &mut PgConnection) -> Result<(), Error> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM staff_notifications WHERE id=$1 OR (user_id=$2 AND record_type='crm_lead' AND record_id=$3 AND record_version=$4 AND message=$5))",
        )
        .bind(format!("crm-notice-{}", self.facts.command_key))
        .bind(&self.facts.recipient)
        .bind(&self.facts.lead_id)
        .bind(self.facts.version)
        .bind(CRM_LEAD_NOTICE)
        .fetch_one(&mut *c)
        .await?;
        if exists {
            return Err(command_changed().into());
        }
        Ok(())
    }
    async fn require_after(&self, c: &mut PgConnection) -> Result<(), Error> {
        let row: Option<(String, String, i64, i64)> = sqlx::query_as(
            "SELECT owner_id,status,version,updated_at FROM crm_leads WHERE id=$1 AND company_id=$2",
        )
        .bind(&self.facts.lead_id)
        .bind(&self.facts.company_id)
        .fetch_optional(&mut *c)
        .await?;
        if row.as_ref().is_none_or(|(owner, _, version, updated_at)| {
            owner != &self.facts.recipient
                || *version != self.facts.version
                || *updated_at != self.facts.updated_at
        }) {
            return Err(command_changed().into());
        }
        Ok(())
    }
}

fn lead_notification_facts(facts: &ChangedCrmLeadFacts) -> CrmLeadNotificationFacts {
    CrmLeadNotificationFacts {
        command_key: facts.command_key.clone(),
        company_id: facts.company_id.clone(),
        recipient: facts.owner_id.clone(),
        lead_id: facts.lead_id.clone(),
        version: facts.version,
        updated_at: facts.updated_at,
    }
}

fn opportunity_notification_facts(facts: &ChangedCrmOpportunityFacts) -> CrmLeadNotificationFacts {
    CrmLeadNotificationFacts {
        command_key: facts.command_key.clone(),
        company_id: facts.company_id.clone(),
        recipient: facts.owner_id.clone(),
        lead_id: facts.lead_id.clone(),
        version: facts.lead_version,
        updated_at: facts.updated_at,
    }
}

fn qualified_lead_notification_facts(facts: &QualifiedCrmLeadFacts) -> CrmLeadNotificationFacts {
    CrmLeadNotificationFacts {
        command_key: facts.command_key.clone(),
        company_id: facts.company_id.clone(),
        recipient: facts.owner_id.clone(),
        lead_id: facts.lead_id.clone(),
        version: facts.version,
        updated_at: facts.updated_at,
    }
}

enum Prepared {
    Lead(PreparedLeadChange),
    Qualification {
        input: LeadChangeInput,
        currency: String,
        link: CurrentCrmReviewedAccountLink,
    },
    Opportunity(PreparedOpportunityChange),
}

enum Written {
    Lead {
        retained: RetainedCrmLeadChange,
        notification: RetainedCrmLeadNotification,
    },
    Qualification {
        retained: OwnedCrmQualificationRetention,
        link: CurrentCrmReviewedAccountLink,
        notification: RetainedCrmLeadNotification,
    },
    Opportunity {
        retained: RetainedCrmOpportunityChange,
        notification: RetainedCrmLeadNotification,
    },
}

struct Effects<'a, W> {
    current: &'a AuthorizedWorkContext,
    command: &'a CrmLeadCommand,
    write_clock: &'a W,
    recipient_locks: Option<SalesRecipientSourceLocks>,
    recipient: Option<CurrentSalesRecipient>,
    pms: Option<CrmPmsReservationWitness>,
    prepared: Option<Prepared>,
    written: Option<Written>,
}

impl<W: Clock + Sync> Effects<'_, W> {
    async fn inspect_recipient(
        &mut self,
        c: &mut PgConnection,
        user_id: &str,
        branch_id: &str,
        department_id: Option<&str>,
    ) -> Result<(), Error> {
        let locks = self
            .recipient_locks
            .as_ref()
            .ok_or_else(command_changed)?;
        let recipient = inspect_sales_recipient(
            c,
            locks,
            SalesRecipientRequest {
                company_id: self.current.selection().workspace().company_id.clone(),
                user_id: user_id.to_owned(),
                branch_id: branch_id.to_owned(),
                department_id: department_id.map(str::to_owned),
            },
        )
        .await?;
        if !recipient.is_eligible() {
            return Err(recipient_required().into());
        }
        self.recipient = Some(recipient);
        Ok(())
    }
}

impl<W: Clock + Sync> PgOwnerCommandEffects for Effects<'_, W> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_commercial_authority_sources(c).await?;
        let mut preparation = prepare_sales_recipient_sources(c).await?;
        lock_field_service_customer_sources(preparation.connection()).await?;
        sqlx::query("LOCK TABLE public.commerce_settings IN SHARE MODE")
            .execute(&mut *preparation.connection())
            .await?;
        lock_crm_pms_reservation_sources(preparation.connection()).await?;
        erpx_crm_server::public::activity_source::lock_crm_activity_sources(
            preparation.connection(),
        )
        .await?;
        lock_crm_activity_notifications(preparation.connection()).await?;
        lock_crm_reviewed_account_link_sources(preparation.connection()).await?;
        self.recipient_locks = Some(preparation.bind().await?);
        Ok(())
    }

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let actor = actor_for(self.current)?;
        let now = self.write_clock.now().get();
        match self.command {
            CrmLeadCommand::Lead {
                key: _,
                lead_id,
                input,
            } => {
                if !native_lead_action(&input.action) {
                    return Err(not_native(&input.action).into());
                }
                if input.action == "qualify" {
                    let mut commands = PgCrmLeadCommands::new(c);
                    let prepared = commands
                        .prepare_crm_qualification(&actor, lead_id, input)
                        .await?;
                    require_lead_scope(
                        self.current,
                        &prepared.record.branch_id,
                        prepared.record.department_id.as_deref(),
                    )?;
                    self.inspect_recipient(
                        c,
                        &prepared.record.owner_id,
                        &prepared.record.branch_id,
                        prepared.record.department_id.as_deref(),
                    )
                    .await?;
                    let party = prepared.plan.customer_id.as_deref().ok_or_else(|| {
                        BusinessError::invalid("CRM_LEAD_INPUT_INVALID", "Use a customer.")
                    })?;
                    let workspace = self.current.selection().workspace();
                    let link = inspect_crm_reviewed_account_link(
                        c,
                        CrmReviewedAccountLinkRequest {
                            company_id: workspace.company_id.clone(),
                            branch_id: Some(prepared.record.branch_id.clone()),
                            department_id: prepared.record.department_id.clone(),
                            lead_id: lead_id.clone(),
                            finance_party_id: party.to_owned(),
                        },
                    )
                    .await?;
                    link.require_current(c).await?;
                    let customer = read_current_field_service_customer(
                        c,
                        &workspace.company_id,
                        &RecordId::new(party.to_owned())?,
                    )
                    .await?
                    .ok_or_else(customer_changed)?;
                    if customer.facts().status != "active" {
                        return Err(customer_changed().into());
                    }
                    let currency = commerce_currency(c, workspace.company_id.as_str())
                        .await?
                        .ok_or_else(currency_required)?;
                    let opportunity_id = format!("opportunity-{}", self.command.key().as_str());
                    let receipt = LeadChangeReceipt {
                        id: lead_id.clone(),
                        version: input.expected_version + 1,
                        opportunity_id: Some(opportunity_id),
                    };
                    let result = CommandJson::from_serializable(&receipt)?;
                    let version = receipt.version;
                    self.prepared = Some(Prepared::Qualification {
                        input: input.clone(),
                        currency,
                        link,
                    });
                    return Ok(WorkflowOutput {
                        version,
                        result,
                        event_scope: None,
                    });
                }
                let mut commands = PgCrmLeadCommands::new(c);
                let prepared = commands.prepare_lead_change(&actor, lead_id, input).await?;
                require_lead_scope(
                    self.current,
                    &prepared.record.branch_id,
                    prepared.record.department_id.as_deref(),
                )?;
                let recipient = match input.action.as_str() {
                    "reassign" => prepared
                        .plan
                        .owner_id
                        .as_deref()
                        .ok_or_else(recipient_required)?,
                    "disqualify" => prepared.record.owner_id.as_str(),
                    _ => "",
                };
                if !recipient.is_empty() {
                    self.inspect_recipient(
                        c,
                        recipient,
                        &prepared.record.branch_id,
                        prepared.record.department_id.as_deref(),
                    )
                    .await?;
                }
                let receipt = LeadChangeReceipt {
                    id: lead_id.clone(),
                    version: prepared.plan.expected_version + 1,
                    opportunity_id: None,
                };
                let result = CommandJson::from_serializable(&receipt)?;
                let version = receipt.version;
                self.prepared = Some(Prepared::Lead(prepared));
                Ok(WorkflowOutput {
                    version,
                    result,
                    event_scope: None,
                })
            }
            CrmLeadCommand::Opportunity {
                key: _,
                lead_id,
                input,
            } => {
                if !native_opportunity_action(&input.action) {
                    return Err(not_native(&input.action).into());
                }
                let mut commands = PgCrmLeadCommands::new(c);
                let mut prepared = commands
                    .prepare_opportunity_change(&actor, lead_id, input)
                    .await?;
                require_lead_scope(
                    self.current,
                    &prepared.lead.branch_id,
                    prepared.lead.department_id.as_deref(),
                )?;
                if matches!(
                    input.action.as_str(),
                    "link-quote" | "negotiate" | "win" | "win-pms" | "lose"
                ) {
                    self.inspect_recipient(
                        c,
                        &prepared.lead.owner_id,
                        &prepared.lead.branch_id,
                        prepared.lead.department_id.as_deref(),
                    )
                    .await?;
                }
                if matches!(input.action.as_str(), "link-quote" | "negotiate" | "win") {
                    let workspace = self.current.selection().workspace();
                    let link = inspect_crm_reviewed_account_link(
                        c,
                        CrmReviewedAccountLinkRequest {
                            company_id: workspace.company_id.clone(),
                            branch_id: Some(prepared.lead.branch_id.clone()),
                            department_id: prepared.lead.department_id.clone(),
                            lead_id: lead_id.clone(),
                            finance_party_id: prepared.opportunity.customer_id.clone(),
                        },
                    )
                    .await?;
                    link.require_current(c).await?;
                    match input.action.as_str() {
                        "link-quote" => {
                            let quote_id = prepared.plan.quote_id.as_deref().ok_or_else(|| {
                                BusinessError::invalid(
                                    "CRM_OPPORTUNITY_INPUT_INVALID",
                                    "Use a quote.",
                                )
                            })?;
                            let quote =
                                current_commerce_order(c, self.current, quote_id, now).await?;
                            require_commerce_order(
                                &quote,
                                "quote",
                                &["confirmed"],
                                &prepared.opportunity.customer_id,
                                &prepared.lead.branch_id,
                                prepared.lead.department_id.as_deref(),
                                &prepared.opportunity.currency,
                                prepared.plan.quote_version,
                            )?;
                            prepared.reference_minor = Some(quote.subtotal_minor);
                        }
                        "negotiate" => {
                            let quote_id =
                                prepared.opportunity.quote_id.as_deref().ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::Conflict,
                                        "CRM_QUOTATION_REQUIRED",
                                        "Link an approved quotation first.",
                                    )
                                })?;
                            let quote =
                                current_commerce_order(c, self.current, quote_id, now).await?;
                            require_commerce_order(
                                &quote,
                                "quote",
                                &["confirmed"],
                                &prepared.opportunity.customer_id,
                                &prepared.lead.branch_id,
                                prepared.lead.department_id.as_deref(),
                                &prepared.opportunity.currency,
                                prepared.opportunity.quote_version,
                            )?;
                        }
                        "win" => {
                            let sales_id = prepared.plan.sales_id.as_deref().ok_or_else(|| {
                                BusinessError::invalid(
                                    "CRM_OPPORTUNITY_INPUT_INVALID",
                                    "Use a sales order.",
                                )
                            })?;
                            let sale =
                                current_commerce_order(c, self.current, sales_id, now).await?;
                            require_commerce_order(
                                &sale,
                                "sales",
                                &["confirmed", "partially_fulfilled", "fulfilled"],
                                &prepared.opportunity.customer_id,
                                &prepared.lead.branch_id,
                                prepared.lead.department_id.as_deref(),
                                &prepared.opportunity.currency,
                                prepared.plan.sales_version,
                            )?;
                            if sale.source_id.as_deref() != prepared.opportunity.quote_id.as_deref()
                            {
                                return Err(BusinessError::new(
                                    FailureKind::Conflict,
                                    "CRM_SOURCE_CHANGED",
                                    "The confirmed sale is not converted from the linked quotation.",
                                )
                                .into());
                            }
                            let quote_id =
                                prepared.opportunity.quote_id.as_deref().ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::Conflict,
                                        "CRM_QUOTATION_REQUIRED",
                                        "Link an approved quotation first.",
                                    )
                                })?;
                            let quote =
                                current_commerce_order(c, self.current, quote_id, now).await?;
                            require_commerce_order(
                                &quote,
                                "quote",
                                &["converted"],
                                &prepared.opportunity.customer_id,
                                &prepared.lead.branch_id,
                                prepared.lead.department_id.as_deref(),
                                &prepared.opportunity.currency,
                                None,
                            )?;
                            prepared.reference_minor = Some(sale.subtotal_minor);
                        }
                        _ => {}
                    }
                }
                if input.action == "win-pms" {
                    let workspace = self.current.selection().workspace();
                    let reservation_id =
                        prepared.plan.reservation_id.as_deref().ok_or_else(|| {
                            BusinessError::invalid(
                                "CRM_OPPORTUNITY_INPUT_INVALID",
                                "Use a reservation.",
                            )
                        })?;
                    let property_id = prepared.plan.property_id.as_deref().ok_or_else(|| {
                        BusinessError::invalid("CRM_OPPORTUNITY_INPUT_INVALID", "Use a property.")
                    })?;
                    let witness = inspect_crm_pms_reservation(
                        c,
                        workspace.company_id.as_str(),
                        &prepared.lead.branch_id,
                        lead_id,
                        reservation_id,
                        property_id,
                    )
                    .await?;
                    prepared.reference_minor = Some(witness.expected_minor);
                    self.pms = Some(witness);
                }
                let receipt = OpportunityChangeReceipt {
                    id: lead_id.clone(),
                    version: prepared.plan.expected_version + 1,
                    lead_version: prepared.plan.lead_version + 1,
                    stage: prepared.plan.stage.clone(),
                };
                let result = CommandJson::from_serializable(&receipt)?;
                let version = receipt.version;
                self.prepared = Some(Prepared::Opportunity(prepared));
                Ok(WorkflowOutput {
                    version,
                    result,
                    event_scope: None,
                })
            }
        }
    }

    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let now = self.write_clock.now().get();
        match self.prepared.take().ok_or_else(command_changed)? {
            Prepared::Lead(prepared) => {
                let command_key = self.command.key().as_str().to_owned();
                let actor = actor_for(self.current)?;
                let retained = PgCrmLeadCommands::new(c)
                    .apply_lead_change(&actor, self.command.lead_id(), &command_key, prepared, now)
                    .await?;
                let facts = lead_notification_facts(retained.facts());
                let source = LeadNotificationSource { facts };
                let notification = prepare_crm_lead_notification(c, &source)
                    .await?
                    .persist(c)
                    .await?;
                self.written = Some(Written::Lead {
                    retained,
                    notification,
                });
            }
            Prepared::Qualification {
                input,
                currency,
                link,
            } => {
                let command_key = self.command.key().as_str().to_owned();
                let actor = actor_for(self.current)?;
                let retained = apply_crm_qualification_retained(
                    c,
                    CrmQualificationArgs {
                        actor: &actor,
                        lead_id: self.command.lead_id(),
                        command_key: &command_key,
                        input: &input,
                        currency: &currency,
                        link: &link,
                        now,
                    },
                )
                .await?;
                let facts = qualified_lead_notification_facts(retained.facts());
                let source = LeadNotificationSource { facts };
                let notification = prepare_crm_lead_notification(c, &source)
                    .await?
                    .persist(c)
                    .await?;
                let retained = retained.retain_owned();
                self.written = Some(Written::Qualification {
                    retained,
                    link,
                    notification,
                });
            }
            Prepared::Opportunity(prepared) => {
                if let Some(witness) = self.pms.as_ref() {
                    witness.require_current(c).await?;
                }
                let command_key = self.command.key().as_str().to_owned();
                let actor = actor_for(self.current)?;
                let retained = PgCrmLeadCommands::new(c)
                    .apply_opportunity_change(
                        &actor,
                        self.command.lead_id(),
                        &command_key,
                        prepared,
                        now,
                    )
                    .await?;
                let facts = opportunity_notification_facts(retained.facts());
                let source = LeadNotificationSource { facts };
                let notification = prepare_crm_lead_notification(c, &source)
                    .await?
                    .persist(c)
                    .await?;
                self.written = Some(Written::Opportunity {
                    retained,
                    notification,
                });
            }
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *c)
            .await?;
        match self.written.as_ref().ok_or_else(command_changed)? {
            Written::Lead {
                retained,
                notification,
            } => {
                retained.require_current(c).await?;
                let source = LeadNotificationSource {
                    facts: lead_notification_facts(retained.facts()),
                };
                notification.require_current(c, &source).await?;
            }
            Written::Qualification {
                retained,
                link,
                notification,
            } => {
                retained.require_current(c, link).await?;
                let source = LeadNotificationSource {
                    facts: qualified_lead_notification_facts(retained.facts()),
                };
                notification.require_current(c, &source).await?;
            }
            Written::Opportunity {
                retained,
                notification,
            } => {
                retained.require_current(c).await?;
                let source = LeadNotificationSource {
                    facts: opportunity_notification_facts(retained.facts()),
                };
                notification.require_current(c, &source).await?;
            }
        }
        Ok(())
    }
}

/// Execute one native CRM owner command in the caller's retained unit.
pub async fn execute_crm_command<W: Clock + Sync, G: Clock + Sync, I: IdentifierSource>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    command: &CrmLeadCommand,
    mode: PackageEnforcementMode,
    write_clock: &W,
    guard_clock: &G,
    identifiers: &mut I,
) -> Result<CommandOutcome, Error> {
    let request = command.request()?;
    let mut authority = Authority {
        current,
        command,
        mode,
        clock: guard_clock,
        catalogue: current_package_catalogue()?,
        purchase: None,
    };
    let mut effects = Effects {
        current,
        command,
        write_clock,
        recipient_locks: None,
        recipient: None,
        pms: None,
        prepared: None,
        written: None,
    };
    PgCommandLedger::new(
        current.selection().workspace().company_id.clone(),
        c,
        &mut authority,
        write_clock,
        identifiers,
    )
    .execute(&request, &mut effects)
    .await
}

#[derive(Clone, Copy)]
struct CrmCommandSources;

impl HoldingWorkSourcePreparation for CrmCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            let mut preparation = prepare_sales_recipient_sources(c).await?;
            lock_field_service_customer_sources(preparation.connection()).await?;
            sqlx::query("LOCK TABLE public.commerce_settings IN SHARE MODE")
                .execute(&mut *preparation.connection())
                .await?;
            lock_crm_pms_reservation_sources(preparation.connection()).await?;
            erpx_crm_server::public::activity_source::lock_crm_activity_sources(
                preparation.connection(),
            )
            .await?;
            lock_crm_activity_notifications(preparation.connection()).await?;
            lock_crm_reviewed_account_link_sources(preparation.connection()).await?;
            preparation.bind().await?;
            Ok(())
        })
    }
}

struct CrmCommandIds;
impl IdentifierSource for CrmCommandIds {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

pub struct CrmCommandService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CrmConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CrmCommandService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.sales".into(),
            module: Some("crm".into()),
            destination: "crm".into(),
            api: true,
        }
    }

    fn verify(&self, selection: &HoldingWorkspaceRequest) -> Result<(), BusinessError> {
        self.configuration.verify_request(selection)
    }

    pub async fn change_lead(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        key: CommandKey,
        lead_id: String,
        input: LeadChangeInput,
    ) -> Result<Value, Error> {
        self.verify(&selection)?;
        selection.mutation = true;
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                Self::access(),
                CrmCommandSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let lead_id = lead_id.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        configuration.resolve(current)?;
                        current.require_permission("commerce.read")?;
                        let command = CrmLeadCommand::Lead {
                            key,
                            lead_id,
                            input,
                        };
                        let mut identifiers = CrmCommandIds;
                        let outcome = execute_crm_command(
                            connection,
                            current,
                            &command,
                            PackageEnforcementMode::Enforced,
                            clock.as_ref(),
                            clock.as_ref(),
                            &mut identifiers,
                        )
                        .await?;
                        serde_json::from_str(outcome.result.as_str()).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "CRM_COMMAND_RESULT_INVALID",
                                "The CRM command result is unavailable.",
                            )
                            .into()
                        })
                    })
                },
            )
            .await
    }

    pub async fn change_opportunity(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        key: CommandKey,
        lead_id: String,
        input: OpportunityChangeInput,
    ) -> Result<Value, Error> {
        self.verify(&selection)?;
        selection.mutation = true;
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                Self::access(),
                CrmCommandSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let lead_id = lead_id.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        configuration.resolve(current)?;
                        current.require_permission("commerce.sales")?;
                        current.require_permission("commerce.read")?;
                        let command = CrmLeadCommand::Opportunity {
                            key,
                            lead_id,
                            input,
                        };
                        let mut identifiers = CrmCommandIds;
                        let outcome = execute_crm_command(
                            connection,
                            current,
                            &command,
                            PackageEnforcementMode::Enforced,
                            clock.as_ref(),
                            clock.as_ref(),
                            &mut identifiers,
                        )
                        .await?;
                        serde_json::from_str(outcome.result.as_str()).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "CRM_COMMAND_RESULT_INVALID",
                                "The CRM command result is unavailable.",
                            )
                            .into()
                        })
                    })
                },
            )
            .await
    }
}

pub struct CrmCommandBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CrmCommandService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CrmCommandBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CrmCommandService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        command_context(
            self.policy.as_ref(),
            self.scopes.as_ref(),
            &self.service.configuration,
            headers,
        )
    }
}

fn command_context(
    policy: &AccountPolicy,
    scopes: &dyn BusinessScopeSlugs,
    configuration: &CrmConfiguration,
    headers: &HeaderMap,
) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
    let inbound = parse_inbound_account_request(policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found());
    }
    let (branch, department) = scopes.slugs(headers)?;
    let field = |name: &'static str| -> Result<&str, BusinessError> {
        let mut values = headers.get_all(name).iter();
        let first = values.next();
        if values.next().is_some() {
            return Err(BusinessError::invalid(
                "CRM_CONTEXT_REQUIRED",
                "Use one current work context.",
            ));
        }
        first
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "CRM_CONTEXT_REQUIRED",
                    "Use the current work revision and assignment.",
                )
            })
    };
    let revision = field("x-erpx-context-revision")?
        .parse::<i64>()
        .map_err(|_| {
            BusinessError::invalid("CRM_CONTEXT_REQUIRED", "Use the current work revision.")
        })?;
    if revision < 0 {
        return Err(BusinessError::invalid(
            "CRM_CONTEXT_REQUIRED",
            "Use the current work revision.",
        ));
    }
    let assignment_id = AssignmentId::new(field("x-erpx-context-assignment")?)?;
    let assignment_version = field("x-erpx-context-assignment-version")?
        .parse::<i64>()
        .map_err(|_| {
            BusinessError::invalid(
                "CRM_CONTEXT_REQUIRED",
                "Use the current assignment version.",
            )
        })?;
    if assignment_version < 1 {
        return Err(BusinessError::invalid(
            "CRM_CONTEXT_REQUIRED",
            "Use the current assignment version.",
        ));
    }
    let company_id = match configuration.company() {
        Some(company) => company.clone(),
        None => {
            let company = CompanyId::new(field("x-erpx-context-company")?).map_err(|_| {
                BusinessError::invalid(
                    "CRM_CONTEXT_REQUIRED",
                    "Use the current work company.",
                )
            })?;
            if !configuration.companies.contains(&company) {
                return Err(scope());
            }
            company
        }
    };
    Ok((
        inbound.into_proof(),
        HoldingWorkspaceRequest {
            company_id,
            branch_slug: branch,
            department_slug: department,
            expected: Some(ExpectedWorkSelection {
                revision,
                assignment_id,
                assignment_version,
            }),
            mutation: false,
        },
    ))
}

impl<C: Clock + Send + Sync + 'static> CrmLeadCommandHttpBackend for CrmCommandBackend<C> {
    fn change_lead<'a>(
        &'a self,
        request: CrmLeadCommandHttpRequest<'a>,
    ) -> CrmLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: LeadChangeInput = serde_json::from_value(request.body.clone())
                .map_err(|_| crate::crm::command_request_invalid())?;
            if !native_lead_action(&input.action) {
                return Err(not_native(&input.action));
            }
            self.service
                .change_lead(
                    request.host,
                    proof,
                    selection,
                    request.key.clone(),
                    request.lead_id.to_owned(),
                    input,
                )
                .await
                .map_err(business)
        })
    }

    fn change_opportunity<'a>(
        &'a self,
        request: CrmLeadCommandHttpRequest<'a>,
    ) -> CrmLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: OpportunityChangeInput = serde_json::from_value(request.body.clone())
                .map_err(|_| crate::crm::command_request_invalid())?;
            if !native_opportunity_action(&input.action) {
                return Err(not_native(&input.action));
            }
            self.service
                .change_opportunity(
                    request.host,
                    proof,
                    selection,
                    request.key.clone(),
                    request.lead_id.to_owned(),
                    input,
                )
                .await
                .map_err(business)
        })
    }
}

fn command_request_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_COMMAND_REQUEST_INVALID",
        "Use one bounded CRM command.",
    )
}

// ---------------------------------------------------------------------------
// Native CRM activity commands
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub enum CrmActivityCommand {
    Create {
        key: CommandKey,
        input: ActivityCreateInput,
    },
    Change {
        key: CommandKey,
        activity_id: String,
        input: ActivityChangeInput,
    },
}

impl CrmActivityCommand {
    fn key(&self) -> &CommandKey {
        match self {
            Self::Create { key, .. } | Self::Change { key, .. } => key,
        }
    }
    fn operation(&self) -> String {
        match self {
            Self::Create { .. } => "crm.activity.create".into(),
            Self::Change { input, .. } => format!("crm.activity.{}", input.action),
        }
    }
    fn record_id(&self) -> String {
        match self {
            Self::Create { key, .. } => create_record_id(key.as_str()),
            Self::Change { activity_id, .. } => activity_id.clone(),
        }
    }
    fn purpose(&self) -> CapabilityPurpose {
        match self {
            Self::Create { .. } => CapabilityPurpose::NewWork,
            Self::Change { .. } => CapabilityPurpose::SettleExisting,
        }
    }
    fn extra_permission(&self) -> Option<&'static str> {
        match self {
            Self::Change { input, .. } if input.action == "reassign" => Some("commerce.approve"),
            _ => None,
        }
    }
    fn request(&self) -> Result<WorkflowRequest, BusinessError> {
        let input = match self {
            Self::Create { input, .. } => CommandJson::from_serializable(input)?,
            Self::Change { input, .. } => CommandJson::from_serializable(input)?,
        };
        Ok(WorkflowRequest {
            key: self.key().as_str().to_owned(),
            operation: self.operation(),
            record_id: self.record_id(),
            input,
        })
    }
}

fn activity_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
    )
}

fn activity_actor(current: &AuthorizedWorkContext) -> ActivityActor {
    let workspace = current.selection().workspace();
    ActivityActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        can_sales: current.has_permission("commerce.sales"),
        can_manage: current.has_permission("commerce.approve"),
        has_read: current.has_permission("commerce.read"),
        same_person_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect(),
    }
}

struct ActivityAuthority<'a, G> {
    current: &'a AuthorizedWorkContext,
    command: &'a CrmActivityCommand,
    mode: PackageEnforcementMode,
    clock: &'a G,
    catalogue: CommercialCatalogue,
    purchase: Option<PurchaseWitness>,
}

impl<G: Clock + Sync> ActivityAuthority<'_, G> {
    fn bind(&self, request: &WorkflowRequest) -> Result<CommandActor, BusinessError> {
        self.current.require_permission("commerce.sales")?;
        self.current.require_permission("commerce.read")?;
        if let Some(permission) = self.command.extra_permission() {
            self.current.require_permission(permission)?;
        }
        let expected = self.command.request()?;
        if !self.current.modules().iter().any(|module| module == "crm")
            || self.clock.now().get() >= self.current.expires_at()
            || request.key != expected.key
            || request.operation != expected.operation
            || request.record_id != expected.record_id
            || request.input.as_str() != expected.input.as_str()
        {
            return Err(command_changed());
        }
        crate::maintenance_parts::command_actor(self.current)
    }
}

impl<G: Clock + Sync> PgCommandAuthority for ActivityAuthority<'_, G> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_commercial_authority_sources(c).await
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        Ok(self.bind(request)?)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        if &self.bind(request)? != actor {
            return Err(command_changed().into());
        }
        let now = self.clock.now();
        let mut purchases = PgCompanyPurchaseReader::new(
            self.current.holding_id().clone(),
            actor.company_id.clone(),
            c,
            &self.catalogue,
        );
        let purpose = match disposition {
            CommandDisposition::Execute => self.command.purpose(),
            CommandDisposition::Replay => CapabilityPurpose::History,
        };
        if let Some(witness) = &self.purchase {
            purchases
                .revalidate(witness, now)
                .await?
                .require_allowed()?;
        } else {
            self.purchase = Some(
                purchases
                    .inspect(
                        &PurchaseRequest {
                            capabilities: vec!["sales.crm".into()],
                            purpose,
                            mode: self.mode,
                        },
                        now,
                    )
                    .await?
                    .require_allowed()?
                    .clone(),
            );
        }
        Ok(())
    }
}

#[derive(Clone)]
struct StoredActivityNotice {
    facts: CrmActivityNotificationFacts,
    branch_id: String,
    department_id: Option<String>,
}

impl StoredActivityNotice {
    async fn require(&self, c: &mut PgConnection) -> Result<(), Error> {
        let facts = &self.facts;
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.crm_lead_activities x JOIN public.crm_leads l ON l.id=x.lead_id AND l.company_id=x.company_id WHERE x.id=$1 AND x.company_id=$2 AND x.owner_id=$3 AND x.status=$4 AND x.version=$5 AND x.updated_at=$6 AND l.branch_id=$7 AND ($8::text IS NULL OR l.department_id=$8))",
        )
        .bind(&facts.activity_id)
        .bind(&facts.company_id)
        .bind(&facts.recipient)
        .bind(&facts.status)
        .bind(facts.version)
        .bind(facts.updated_at)
        .bind(&self.branch_id)
        .bind(self.department_id.as_deref())
        .fetch_one(&mut *c)
        .await?;
        if !found {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "CRM_ACTIVITY_NOTIFICATION_CHANGED",
                "The original CRM activity notification changed.",
            )
            .into());
        }
        Ok(())
    }
}

impl PgCrmActivityNotificationSource for StoredActivityNotice {
    fn facts(&self) -> &CrmActivityNotificationFacts {
        &self.facts
    }
    async fn require_before(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.require(c).await
    }
    async fn require_after(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.require(c).await
    }
}

struct ReassignActivityNotice<'a> {
    retained: &'a RetainedCrmActivityReassign,
    facts: CrmActivityNotificationFacts,
}

impl PgCrmActivityNotificationSource for ReassignActivityNotice<'_> {
    fn facts(&self) -> &CrmActivityNotificationFacts {
        &self.facts
    }
    async fn require_before(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.retained.require_current(c).await
    }
    async fn require_after(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.retained.require_current(c).await
    }
}

fn reassign_notice_facts(retained: &RetainedCrmActivityReassign) -> CrmActivityNotificationFacts {
    let facts = retained.notification_facts();
    CrmActivityNotificationFacts {
        command_key: facts.command_key,
        company_id: facts.company_id,
        recipient: facts.recipient,
        activity_id: facts.activity_id,
        version: facts.version,
        status: facts.status.into(),
        updated_at: facts.updated_at,
    }
}

struct PreparedActivityCreate {
    plan: ActivityCreatePlan,
    input: ActivityCreateInput,
    branch_id: String,
    department_id: Option<String>,
}

struct PreparedActivityChange {
    record: ActivityFacts,
    plan: ActivityChangePlan,
    input: ActivityChangeInput,
    branch_id: String,
    department_id: Option<String>,
}

struct PreparedActivityReassign {
    prepared: PreparedCrmActivityReassign,
}

enum PreparedActivity {
    Create(PreparedActivityCreate),
    Change(PreparedActivityChange),
    Reassign(PreparedActivityReassign),
}

enum WrittenActivity {
    Stored {
        source: StoredActivityNotice,
        notification: RetainedCrmActivityNotification,
    },
    Reassign {
        retained: RetainedCrmActivityReassign,
        notification: RetainedCrmActivityNotification,
    },
}

struct ActivityEffects<'a, W> {
    current: &'a AuthorizedWorkContext,
    command: &'a CrmActivityCommand,
    write_clock: &'a W,
    recipient_locks: Option<SalesRecipientSourceLocks>,
    recipient: Option<CurrentSalesRecipient>,
    prepared: Option<PreparedActivity>,
    written: Option<WrittenActivity>,
}

impl<W: Clock + Sync> ActivityEffects<'_, W> {
    async fn inspect_recipient(
        &mut self,
        c: &mut PgConnection,
        user_id: &str,
        branch_id: &str,
        department_id: Option<&str>,
    ) -> Result<(), Error> {
        let locks = self.recipient_locks.as_ref().ok_or_else(command_changed)?;
        let recipient = inspect_sales_recipient(
            c,
            locks,
            SalesRecipientRequest {
                company_id: self.current.selection().workspace().company_id.clone(),
                user_id: user_id.to_owned(),
                branch_id: branch_id.to_owned(),
                department_id: department_id.map(str::to_owned),
            },
        )
        .await?;
        if !recipient.is_eligible() {
            return Err(recipient_required().into());
        }
        self.recipient = Some(recipient);
        Ok(())
    }

    async fn lead_scope(
        &self,
        c: &mut PgConnection,
        lead_id: &str,
    ) -> Result<(String, Option<String>), Error> {
        let workspace = self.current.selection().workspace();
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT l.branch_id,l.department_id FROM public.crm_leads l WHERE l.id=$1 AND l.company_id=$2 AND ($3::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$4)",
        )
        .bind(lead_id)
        .bind(workspace.company_id.as_str())
        .bind(workspace.branch_id.as_ref().map(|value| value.as_str()))
        .bind(workspace.department_id.as_ref().map(|value| value.as_str()))
        .fetch_optional(&mut *c)
        .await?;
        row.ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
                "Lead not found in this scope.",
            )
            .into()
        })
    }

    async fn activity_scope(
        &self,
        c: &mut PgConnection,
        activity_id: &str,
    ) -> Result<(String, Option<String>), Error> {
        let workspace = self.current.selection().workspace();
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT l.branch_id,l.department_id FROM public.crm_lead_activities x JOIN public.crm_leads l ON l.id=x.lead_id AND l.company_id=x.company_id WHERE x.id=$1 AND x.company_id=$2 AND ($3::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$4)",
        )
        .bind(activity_id)
        .bind(workspace.company_id.as_str())
        .bind(workspace.branch_id.as_ref().map(|value| value.as_str()))
        .bind(workspace.department_id.as_ref().map(|value| value.as_str()))
        .fetch_optional(&mut *c)
        .await?;
        row.ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "CRM_ACTIVITY_NOT_FOUND",
                "CRM activity not found in this scope.",
            )
            .into()
        })
    }

    fn actor(&self) -> ActivityActor {
        activity_actor(self.current)
    }
}

impl<W: Clock + Sync> PgOwnerCommandEffects for ActivityEffects<'_, W> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_commercial_authority_sources(c).await?;
        let mut preparation = prepare_sales_recipient_sources(c).await?;
        lock_crm_activity_sources(preparation.connection()).await?;
        lock_crm_activity_notifications(preparation.connection()).await?;
        self.recipient_locks = Some(preparation.bind().await?);
        Ok(())
    }

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let actor = self.actor();
        let command = self.command.clone();
        match command {
            CrmActivityCommand::Create { key, input } => {
                let plan = validate_create(&actor, &input)?;
                let lead = PgCrmActivityCommands::new(c)
                    .lead(&actor, &plan.lead_id)
                    .await?
                    .ok_or_else(|| {
                        BusinessError::new(
                            FailureKind::NotFound,
                            "CRM_LEAD_NOT_FOUND",
                            "Lead not found in this scope.",
                        )
                    })?;
                require_lead_open(&lead.status, lead.stage.as_deref())?;
                if lead.version != plan.expected_lead_version {
                    return Err(activity_conflict().into());
                }
                let (branch_id, department_id) = self.lead_scope(c, &plan.lead_id).await?;
                self.inspect_recipient(c, &plan.owner_id, &branch_id, department_id.as_deref())
                    .await?;
                let id = create_record_id(key.as_str());
                let result = CommandJson::from_serializable(&serde_json::json!({
                    "id": id,
                    "version": 1,
                    "status": "open",
                }))?;
                self.prepared = Some(PreparedActivity::Create(PreparedActivityCreate {
                    plan,
                    input,
                    branch_id,
                    department_id,
                }));
                Ok(WorkflowOutput {
                    version: 1,
                    result,
                    event_scope: None,
                })
            }
            CrmActivityCommand::Change {
                key,
                activity_id,
                input,
            } => {
                if input.action == "reassign" {
                    let prepared = PgCrmActivityCommands::new(c)
                        .prepare_reassign(&actor, &activity_id, key.as_str(), &input)
                        .await?;
                    let (branch_id, department_id) = self.activity_scope(c, &activity_id).await?;
                    self.inspect_recipient(
                        c,
                        prepared.owner_id(),
                        &branch_id,
                        department_id.as_deref(),
                    )
                    .await?;
                    let version = prepared.expected_version() + 1;
                    let result = CommandJson::from_serializable(&serde_json::json!({
                        "id": activity_id,
                        "version": version,
                        "status": "open",
                    }))?;
                    self.prepared = Some(PreparedActivity::Reassign(PreparedActivityReassign {
                        prepared,
                    }));
                    Ok(WorkflowOutput {
                        version,
                        result,
                        event_scope: None,
                    })
                } else {
                    let record = PgCrmActivityCommands::new(c)
                        .activity(&actor, &activity_id)
                        .await?
                        .ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::NotFound,
                                "CRM_ACTIVITY_NOT_FOUND",
                                "CRM activity not found in this scope.",
                            )
                        })?;
                    let plan = validate_change(&actor, &input, &record.owner_id, &record.status)?;
                    if record.version != input.expected_version {
                        return Err(activity_conflict().into());
                    }
                    let (branch_id, department_id) = self.activity_scope(c, &activity_id).await?;
                    let version = input.expected_version + 1;
                    let result = CommandJson::from_serializable(&serde_json::json!({
                        "id": activity_id,
                        "version": version,
                        "status": plan.status,
                    }))?;
                    self.prepared = Some(PreparedActivity::Change(PreparedActivityChange {
                        record,
                        plan,
                        input,
                        branch_id,
                        department_id,
                    }));
                    Ok(WorkflowOutput {
                        version,
                        result,
                        event_scope: None,
                    })
                }
            }
        }
    }

    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let now = self.write_clock.now().get();
        let actor = self.actor();
        let command_key = self.command.key().as_str().to_owned();
        match self.prepared.take().ok_or_else(command_changed)? {
            PreparedActivity::Create(prepared) => {
                let id = create_record_id(&command_key);
                PgCrmActivityCommands::new(c)
                    .insert_activity(InsertActivityArgs {
                        company_id: &actor.company_id,
                        record_id: &id,
                        command_key: &command_key,
                        created_by: &actor.user_id,
                        plan: &prepared.plan,
                        input: &prepared.input,
                        now,
                    })
                    .await?;
                let source = StoredActivityNotice {
                    facts: CrmActivityNotificationFacts {
                        command_key: command_key.clone(),
                        company_id: actor.company_id.clone(),
                        recipient: prepared.plan.owner_id.clone(),
                        activity_id: id,
                        version: 1,
                        status: "open".into(),
                        updated_at: now,
                    },
                    branch_id: prepared.branch_id,
                    department_id: prepared.department_id,
                };
                let notification = prepare_crm_activity_notification(c, &source)
                    .await?
                    .persist(c)
                    .await?;
                self.written = Some(WrittenActivity::Stored {
                    source,
                    notification,
                });
            }
            PreparedActivity::Change(prepared) => {
                let activity_id = self.command.record_id();
                PgCrmActivityCommands::new(c)
                    .update_activity(UpdateActivityArgs {
                        company_id: &actor.company_id,
                        record_id: &activity_id,
                        command_key: &command_key,
                        actor_id: &actor.user_id,
                        record: &prepared.record,
                        input: &prepared.input,
                        plan: &prepared.plan,
                        now,
                    })
                    .await?;
                let source = StoredActivityNotice {
                    facts: CrmActivityNotificationFacts {
                        command_key: command_key.clone(),
                        company_id: actor.company_id.clone(),
                        recipient: prepared.record.owner_id.clone(),
                        activity_id,
                        version: prepared.input.expected_version + 1,
                        status: prepared.plan.status.clone(),
                        updated_at: now,
                    },
                    branch_id: prepared.branch_id,
                    department_id: prepared.department_id,
                };
                let notification = prepare_crm_activity_notification(c, &source)
                    .await?
                    .persist(c)
                    .await?;
                self.written = Some(WrittenActivity::Stored {
                    source,
                    notification,
                });
            }
            PreparedActivity::Reassign(prepared) => {
                let retained = PgCrmActivityCommands::new(c)
                    .apply_reassign(prepared.prepared, now)
                    .await?;
                let notification = {
                    let source = ReassignActivityNotice {
                        retained: &retained,
                        facts: reassign_notice_facts(&retained),
                    };
                    prepare_crm_activity_notification(c, &source)
                        .await?
                        .persist(c)
                        .await?
                };
                self.written = Some(WrittenActivity::Reassign {
                    retained,
                    notification,
                });
            }
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *c)
            .await?;
        match self.written.as_ref().ok_or_else(command_changed)? {
            WrittenActivity::Stored {
                source,
                notification,
            } => {
                source.require_after(c).await?;
                notification.require_current_with_source(c, source).await?;
            }
            WrittenActivity::Reassign {
                retained,
                notification,
            } => {
                retained.require_current(c).await?;
                let source = ReassignActivityNotice {
                    retained,
                    facts: reassign_notice_facts(retained),
                };
                notification.require_current_with_source(c, &source).await?;
            }
        }
        Ok(())
    }
}

/// Execute one native CRM activity owner command in the caller's retained unit.
pub async fn execute_crm_activity_command<W: Clock + Sync, G: Clock + Sync, I: IdentifierSource>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    command: &CrmActivityCommand,
    mode: PackageEnforcementMode,
    write_clock: &W,
    guard_clock: &G,
    identifiers: &mut I,
) -> Result<CommandOutcome, Error> {
    let request = command.request()?;
    let mut authority = ActivityAuthority {
        current,
        command,
        mode,
        clock: guard_clock,
        catalogue: current_package_catalogue()?,
        purchase: None,
    };
    let mut effects = ActivityEffects {
        current,
        command,
        write_clock,
        recipient_locks: None,
        recipient: None,
        prepared: None,
        written: None,
    };
    PgCommandLedger::new(
        current.selection().workspace().company_id.clone(),
        c,
        &mut authority,
        write_clock,
        identifiers,
    )
    .execute(&request, &mut effects)
    .await
}

pub struct CrmActivityCommandService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CrmConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CrmActivityCommandService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.sales".into(),
            module: Some("crm".into()),
            destination: "crm".into(),
            api: true,
        }
    }

    fn verify(&self, selection: &HoldingWorkspaceRequest) -> Result<(), BusinessError> {
        self.configuration.verify_request(selection)
    }

    async fn run(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        command: CrmActivityCommand,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.verify(&selection)?;
        selection.mutation = true;
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                Self::access(),
                CrmCommandSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        configuration.resolve(current)?;
                        current.require_permission("commerce.sales")?;
                        current.require_permission("commerce.read")?;
                        let mut identifiers = CrmCommandIds;
                        let outcome = execute_crm_activity_command(
                            connection,
                            current,
                            &command,
                            PackageEnforcementMode::Enforced,
                            clock.as_ref(),
                            clock.as_ref(),
                            &mut identifiers,
                        )
                        .await?;
                        let data = serde_json::from_str(outcome.result.as_str()).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "CRM_ACTIVITY_RESULT_INVALID",
                                "The CRM activity result is unavailable.",
                            )
                        })?;
                        Ok(CrmCommandHttpReply {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn create(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        input: ActivityCreateInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.run(
            host,
            proof,
            selection,
            CrmActivityCommand::Create { key, input },
        )
        .await
    }

    pub async fn change(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        activity_id: String,
        input: ActivityChangeInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.run(
            host,
            proof,
            selection,
            CrmActivityCommand::Change {
                key,
                activity_id,
                input,
            },
        )
        .await
    }
}

pub struct CrmActivityCommandBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CrmActivityCommandService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CrmActivityCommandBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CrmActivityCommandService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        command_context(
            self.policy.as_ref(),
            self.scopes.as_ref(),
            &self.service.configuration,
            headers,
        )
    }
}

impl<C: Clock + Send + Sync + 'static> CrmActivityCommandHttpBackend
    for CrmActivityCommandBackend<C>
{
    fn create_activity<'a>(
        &'a self,
        request: CrmActivityCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: ActivityCreateInput = serde_json::from_value(request.body.clone())
                .map_err(|_| activity_request_invalid())?;
            self.service
                .create(request.host, proof, selection, request.key.clone(), input)
                .await
                .map_err(business)
        })
    }

    fn change_activity<'a>(
        &'a self,
        request: CrmActivityCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: ActivityChangeInput = serde_json::from_value(request.body.clone())
                .map_err(|_| activity_request_invalid())?;
            if !matches!(input.action.as_str(), "complete" | "cancel") {
                return Err(activity_request_invalid());
            }
            let activity_id = request
                .activity_id
                .ok_or_else(activity_request_invalid)?
                .to_owned();
            self.service
                .change(
                    request.host,
                    proof,
                    selection,
                    request.key.clone(),
                    activity_id,
                    input,
                )
                .await
                .map_err(business)
        })
    }

    fn reassign_activity<'a>(
        &'a self,
        request: CrmActivityCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: ActivityChangeInput = serde_json::from_value(request.body.clone())
                .map_err(|_| activity_request_invalid())?;
            if input.action != "reassign" {
                return Err(activity_request_invalid());
            }
            let activity_id = request
                .activity_id
                .ok_or_else(activity_request_invalid)?
                .to_owned();
            self.service
                .change(
                    request.host,
                    proof,
                    selection,
                    request.key.clone(),
                    activity_id,
                    input,
                )
                .await
                .map_err(business)
        })
    }
}

fn activity_request_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_ACTIVITY_REQUEST_INVALID",
        "Use one bounded CRM activity command.",
    )
}

#[allow(dead_code)]
fn _activity_router(
    targets: Vec<CrmActivityCommandHttpTarget>,
) -> Result<axum::Router, BusinessError> {
    erpx_crm_server::public::activities_http::crm_activity_command_http_router(targets)
}

impl<C: Clock + Send + Sync + 'static>
    erpx_crm_server::public::crm_case_event_history::CrmCaseEventHistoryHttpBackend
    for CrmBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_crm_server::public::crm_case_event_history::CrmCaseEventHistoryReadRequest<'a>,
    ) -> erpx_crm_server::public::crm_case_event_history::CrmCaseEventHistoryHttpFuture<
        'a,
        erpx_crm_server::public::crm_case_event_history::CrmCaseEventHistoryHttpResponse,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .history(
                    request.host,
                    proof,
                    selection,
                    request.lead_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> CrmService<C> {
    /// Native CRM contact guest-history read with `sales.crm` and
    /// `pms.reservations` history admission.
    pub async fn guest_history(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        contact_id: String,
    ) -> Result<
        erpx_crm_server::public::guest_history::GuestHistoryHttpResponse,
        Error,
    > {
        use erpx_crm_server::public::guest_history::{
            GuestHistoryActor, PgGuestHistory, crm_guest_history,
        };
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                CrmSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let contact_id = contact_id.clone();
                    Box::pin(async move {
                        let company = configuration.resolve(current)?;
                        let holding = current.holding_id().clone();
                        current.require_permission("commerce.read")?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let mut reader = PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        );
                        let crm_request = PurchaseRequest {
                            capabilities: vec!["sales.crm".into()],
                            purpose: CapabilityPurpose::History,
                            mode: PackageEnforcementMode::Enforced,
                        };
                        let crm_purchased = reader
                            .inspect(&crm_request, now)
                            .await
                            .map(|inspection| {
                                inspection
                                    .access
                                    .iter()
                                    .find(|access| access.capability == "sales.crm")
                                    .is_some_and(|access| access.allowed_by_mode)
                            })
                            .unwrap_or(false);
                        let hotel_request = PurchaseRequest {
                            capabilities: vec!["pms.reservations".into()],
                            purpose: CapabilityPurpose::History,
                            mode: PackageEnforcementMode::Enforced,
                        };
                        let hotel_history = reader
                            .inspect(&hotel_request, now)
                            .await
                            .map(|inspection| {
                                inspection
                                    .access
                                    .iter()
                                    .find(|access| access.capability == "pms.reservations")
                                    .is_some_and(|access| access.allowed_by_mode)
                            })
                            .unwrap_or(false);
                        drop(reader);
                        let actor = GuestHistoryActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: company.clone(),
                            branch_id: current.selection().workspace().branch_id.as_ref().map(|id| id.as_str().to_owned()),
                            department_id: current.selection().workspace().department_id.as_ref().map(|id| id.as_str().to_owned()),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            crm_purchased,
                            hotel_history,
                            expires_at: current.expires_at(),
                        };
                        let mut repository = PgGuestHistory::new(connection);
                        let view = crm_guest_history(&actor, &contact_id, &mut repository, now).await?;
                        let data = serde_json::to_value(view).map_err(|_| unavailable())?;
                        Ok(
                            erpx_crm_server::public::guest_history::GuestHistoryHttpResponse {
                                data,
                                context: context(current),
                            },
                        )
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_crm_server::public::guest_history::GuestHistoryHttpBackend for CrmBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_crm_server::public::guest_history::GuestHistoryReadRequest<'a>,
    ) -> erpx_crm_server::public::guest_history::GuestHistoryHttpFuture<
        'a,
        erpx_crm_server::public::guest_history::GuestHistoryHttpResponse,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .guest_history(
                    request.host,
                    proof,
                    selection,
                    request.contact_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

use erpx_crm_server::public::workspace_detail::{
    CrmReferenceCapability, CrmSupportSourcePort, CrmWorkspaceDetailActor, CrmWorkspaceDetailFuture,
    CrmWorkspaceDetailRepository, CrmWorkspacePurchases, CrmWorkspaceScope, PgCrmWorkspaceDetail,
};

/// Development package switch for one capability family, identical to the
/// retained TypeScript `developmentPackageEnforcementMode` reader: unset is
/// disabled, invalid values fail closed, and non-disabled modes are local-only.
fn workspace_package_mode(key: &str) -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var(key).unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Current Commercial purchase controls for the workspace/detail reads.
/// Disabled billing keeps the retained unfiltered shape; otherwise every
/// capability purpose is inspected and a missing access stays `None` so the
/// owner fails closed with `CRM_WORKSPACE_ENTITLEMENT_UNPROVEN`.
async fn workspace_purchases(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    now: TimestampMillis,
) -> Result<CrmWorkspacePurchases, Error> {
    use erpx_crm_server::public::pipeline::CrmPurchaseControls;
    if workspace_package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
        == PackageEnforcementMode::Disabled
    {
        return Ok(CrmWorkspacePurchases::billing_disabled());
    }
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
    let capabilities = ["sales.crm", "sales.marketing", "pms.reservations"];
    let mut inspections = Vec::new();
    for purpose in [
        CapabilityPurpose::History,
        CapabilityPurpose::NewWork,
        CapabilityPurpose::SettleExisting,
    ] {
        inspections.push(
            reader
                .inspect(
                    &PurchaseRequest {
                        capabilities: capabilities.iter().map(|cap| cap.to_string()).collect(),
                        purpose,
                        mode: PackageEnforcementMode::Enforced,
                    },
                    now,
                )
                .await
                .map_err(business)?,
        );
    }
    let revision = inspections[0].revision.clone();
    let controls = |capability: &str| -> Option<CrmPurchaseControls> {
        let allowed = |index: usize| {
            inspections[index]
                .access
                .iter()
                .find(|access| access.capability == capability)
                .map(|access| access.allowed_by_mode)
        };
        Some(CrmPurchaseControls {
            history: allowed(0)?,
            new_work: allowed(1)?,
            settle_existing: allowed(2)?,
            revision: revision.clone(),
        })
    };
    Ok(CrmWorkspacePurchases {
        enforced: true,
        crm: controls("sales.crm"),
        marketing: controls("sales.marketing"),
        hotel: controls("pms.reservations"),
    })
}

struct CrmWorkspacePurchasesImpl(CrmWorkspacePurchases);

impl erpx_crm_server::public::workspace_detail::CrmWorkspacePurchasePort
    for CrmWorkspacePurchasesImpl
{
    type Error = Error;

    fn purchases<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, CrmWorkspacePurchases, Self::Error> {
        let purchases = self.0.clone();
        Box::pin(async move { Ok(purchases) })
    }
}

/// Positional `?` binds become `$1..$n` outside string literals, exactly as
/// the CRM workspace adapter renders its owner read plans.
fn support_dollar_binds(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut bind = 0usize;
    let mut in_single = false;
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_single {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().expect("escaped quote"));
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        match ch {
            '\'' => {
                in_single = true;
                out.push(ch);
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

fn support_statement(
    kind: &str,
) -> Result<
    &'static erpx_support_server::public::native_support_read_sql::NativeSupportReadStatement,
    Error,
> {
    erpx_support_server::public::native_support_read_sql::read_statement(kind)
        .ok_or_else(|| unavailable().into())
}

/// One ports object on the caller's serializable unit: CRM workspace reads
/// through [`PgCrmWorkspaceDetail`] plus Support customer source cases
/// through the Support owner's registered read plan (retained binds: order
/// scope, ticket-actor policy, pos/asset/pms source id sets, customer id).
struct CrmWorkspaceDetailPortsImpl<'c> {
    connection: &'c mut PgConnection,
    holding: HoldingId,
    now: TimestampMillis,
    actor: CrmWorkspaceDetailActor,
}

impl CrmWorkspaceDetailPortsImpl<'_> {
    async fn support_history(&mut self) -> Result<bool, Error> {
        if workspace_package_mode("ERPX_SUPPORT_PACKAGE_ENFORCEMENT")?
            == PackageEnforcementMode::Disabled
        {
            return Ok(true);
        }
        let catalogue = current_package_catalogue()?;
        let mut reader = PgCompanyPurchaseReader::new(
            self.holding.clone(),
            self.actor.company_id.clone(),
            &mut *self.connection,
            &catalogue,
        );
        let inspection = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: vec!["support.tickets".into()],
                    purpose: CapabilityPurpose::History,
                    mode: PackageEnforcementMode::Enforced,
                },
                self.now,
            )
            .await
            .map_err(business)?;
        Ok(inspection
            .access
            .iter()
            .find(|access| access.capability == "support.tickets")
            .is_some_and(|access| access.allowed_by_mode))
    }

    async fn pos_source_ids(&mut self) -> Result<Vec<String>, Error> {
        let actor = self.actor.clone();
        if !actor.has("pos.read") || actor.department_id.is_some() {
            return Ok(Vec::new());
        }
        let kind = if workspace_package_mode("ERPX_POS_PACKAGE_ENFORCEMENT")?
            == PackageEnforcementMode::Enforced
        {
            "support_rd_ticket_source_pos_ids_enforced"
        } else {
            "support_rd_ticket_source_pos_ids"
        };
        let statement = support_statement(kind)?;
        let sql = support_dollar_binds(statement.sql);
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.clone())
            .bind(actor.branch_id.clone())
            .bind(actor.department_id.clone())
            .bind(actor.department_id.clone())
            .bind(actor.assignment_id.clone())
            .bind(actor.user_id.clone())
            .bind(actor.role.clone())
            .fetch_all(&mut *self.connection)
            .await
            .map_err(Error::from)
    }

    async fn pms_source_ids(&mut self) -> Result<Vec<String>, Error> {
        let actor = self.actor.clone();
        if !actor.has("pms.read") || actor.department_id.is_some() {
            return Ok(Vec::new());
        }
        let flag = |permission: &str| i64::from(actor.has(permission));
        let room = flag("pms.housekeeping") | flag("pms.inspect") | flag("pms.maintenance");
        let stay = flag("pms.frontdesk") | flag("pms.reservations") | flag("pms.cashier");
        let guest = flag("pms.cashier") | flag("pms.reports");
        let scoped = |approve: bool, cashier: bool| -> i64 {
            if approve {
                1
            } else if cashier {
                2
            } else {
                0
            }
        };
        let refund = scoped(actor.has("pms.approve"), actor.has("pms.cashier"));
        let transfer = scoped(actor.has("finance.approve"), actor.has("pms.cashier"));
        let shift = scoped(
            actor.has("pms.approve") || actor.has("pms.audit"),
            actor.has("pms.cashier"),
        );
        let night = flag("pms.audit") | flag("pms.reports");
        let kind = if workspace_package_mode("ERPX_PMS_PACKAGE_ENFORCEMENT")?
            == PackageEnforcementMode::Enforced
        {
            "support_rd_ticket_source_pms_ids_enforced"
        } else {
            "support_rd_ticket_source_pms_ids"
        };
        let statement = support_statement(kind)?;
        let sql = support_dollar_binds(statement.sql);
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(actor.user_id.clone())
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.clone())
            .bind(actor.branch_id.clone())
            .bind(room)
            .bind(stay)
            .bind(guest)
            .bind(refund)
            .bind(transfer)
            .bind(shift)
            .bind(night)
            .bind(actor.assignment_id.clone())
            .bind(actor.assignment_id.clone())
            .fetch_all(&mut *self.connection)
            .await
            .map_err(Error::from)
    }

    async fn support_source_cases(
        &mut self,
        customer_id: &str,
    ) -> Result<Vec<Value>, Error> {
        if !self.support_history().await? {
            return Ok(Vec::new());
        }
        let actor = self.actor.clone();
        let pos_ids = self.pos_source_ids().await?;
        let pms_ids = self.pms_source_ids().await?;
        // Asset source ids cross over HTTP in the retained TS reader
        // (`ERPX_NATIVE_ASSETS_CONFIG` + digest recheck); no Rust composition
        // port exists yet, so asset-sourced tickets stay excluded
        // (fail-closed) until that port lands.
        let asset_ids: Vec<String> = Vec::new();
        let statement = support_statement(
            erpx_support_server::public::native_support_read_sql::RD_SALES_CUSTOMER_SOURCE_CASES,
        )?;
        let sql = support_dollar_binds(statement.sql);
        let rows: Vec<(String, String, String, Option<String>)> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.clone())
                .bind(actor.branch_id.clone())
                .bind(actor.department_id.clone())
                .bind(actor.department_id.clone())
                .bind(actor.assignment_id.clone())
                .bind(actor.user_id.clone())
                .bind(actor.role.clone())
                .bind(serde_json::to_string(&pos_ids).map_err(|_| unavailable())?)
                .bind(serde_json::to_string(&asset_ids).map_err(|_| unavailable())?)
                .bind(serde_json::to_string(&pms_ids).map_err(|_| unavailable())?)
                .bind(customer_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(Error::from)?;
        Ok(rows
            .into_iter()
            .map(|(id, title, status, order_id)| {
                serde_json::json!({
                    "id": id,
                    "title": title,
                    "status": status,
                    "order_id": order_id,
                })
            })
            .collect())
    }
}

impl CrmWorkspaceDetailRepository for CrmWorkspaceDetailPortsImpl<'_> {
    type Error = Error;

    fn records<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        lead_id: Option<&'a str>,
        filtered: bool,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .records(company_id, branch_id, department_id, lead_id, filtered)
                .await
        })
    }

    fn branches<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.branches(company_id, branch_id).await
        })
    }

    fn campaigns<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.campaigns(company_id).await
        })
    }

    fn currency<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.currency(company_id).await
        })
    }

    fn recipients<'a>(
        &'a mut self,
        company_id: &'a str,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.recipients(company_id, lead_id).await
        })
    }

    fn customers<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.customers(company_id).await
        })
    }

    fn quotes<'a>(
        &'a mut self,
        company_id: &'a str,
        customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .quotes(company_id, customer_id, branch_id, department_id)
                .await
        })
    }

    fn sales<'a>(
        &'a mut self,
        company_id: &'a str,
        quote_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.sales(company_id, quote_id).await
        })
    }

    fn guest_candidates<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.guest_candidates(company_id, branch_id).await
        })
    }

    fn reservations<'a>(
        &'a mut self,
        contact_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .reservations(contact_id, company_id, branch_id)
                .await
        })
    }

    fn source_orders<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .source_orders(company_id, account_customer_id, branch_id, department_id)
                .await
        })
    }

    fn source_followups<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .source_followups(company_id, account_customer_id, branch_id, department_id)
                .await
        })
    }

    fn purchase_source_lead<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .purchase_source_lead(lead_id, company_id, branch_id, department_id)
                .await
        })
    }

    fn opportunity_lead_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.opportunity_lead_exists(lead_id).await
        })
    }

    fn purchase_opportunity_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .purchase_opportunity_exists(lead_id, company_id)
                .await
        })
    }

    fn assignment_allowed_commerce_read<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        scope: &'a CrmWorkspaceScope,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository
                .assignment_allowed_commerce_read(actor, scope)
                .await
        })
    }

    fn reference_allowed<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        capability: CrmReferenceCapability,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.reference_allowed(actor, capability).await
        })
    }

    fn history<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repository = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repository.history(lead_id).await
        })
    }
}

impl CrmSupportSourcePort for CrmWorkspaceDetailPortsImpl<'_> {
    type Error = Error;

    fn customer_source_cases<'a>(
        &'a mut self,
        customer_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move { self.support_source_cases(customer_id).await })
    }
}

impl<C: Clock + Send + Sync + 'static> CrmService<C> {
    /// Native CRM workspace/detail reads on the same serializable Holding
    /// unit after the current Account/IAM authority, with current purchase
    /// controls and Support source cases resolved as composition ports.
    pub async fn workspace_detail(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        lead_id: Option<String>,
        include_support: bool,
    ) -> Result<
        erpx_crm_server::public::workspace_detail::CrmWorkspaceDetailHttpResponse,
        Error,
    > {
        use erpx_crm_server::public::workspace_detail::{crm_detail, crm_workspace};
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                CrmSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let lead_id = lead_id.clone();
                    Box::pin(async move {
                        let company = configuration.resolve(current)?;
                        let holding = current.holding_id().clone();
                        current.require_permission("commerce.read")?;
                        let now = clock.now();
                        let purchases =
                            workspace_purchases(&mut *connection, &holding, &company, now)
                                .await?;
                        let assignment = current.selection().assignment();
                        let workspace = current.selection().workspace();
                        let actor = CrmWorkspaceDetailActor {
                            user_id: current.user_id().as_str().to_owned(),
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let mut ports = CrmWorkspaceDetailPortsImpl {
                            connection,
                            holding: holding.clone(),
                            now,
                            actor: actor.clone(),
                        };
                        let mut purchase_port = CrmWorkspacePurchasesImpl(purchases);
                        let data = match &lead_id {
                            Some(lead_id) => {
                                crm_detail(
                                    &actor,
                                    lead_id,
                                    include_support,
                                    &mut ports,
                                    &mut purchase_port,
                                    now,
                                )
                                .await?
                            }
                            None => {
                                crm_workspace(&actor, &mut ports, &mut purchase_port, now)
                                    .await?
                            }
                        };
                        Ok(
                            erpx_crm_server::public::workspace_detail::CrmWorkspaceDetailHttpResponse {
                                data,
                                context: context(current),
                            },
                        )
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_crm_server::public::workspace_detail::CrmWorkspaceDetailHttpBackend for CrmBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_crm_server::public::workspace_detail::CrmWorkspaceDetailHttpReadRequest<'a>,
    ) -> erpx_crm_server::public::workspace_detail::CrmWorkspaceDetailHttpFuture<
        'a,
        erpx_crm_server::public::workspace_detail::CrmWorkspaceDetailHttpResponse,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .workspace_detail(
                    request.host,
                    proof,
                    selection,
                    request.lead_id.map(str::to_owned),
                    request.include_support,
                )
                .await
                .map_err(business)
        })
    }
}

fn identities_access(purchases: &CrmWorkspacePurchases) -> (bool, bool, bool) {
    let crm = purchases
        .crm
        .as_ref()
        .is_some_and(|controls| controls.history);
    let hotel = purchases
        .hotel
        .as_ref()
        .is_some_and(|controls| controls.history);
    (
        !purchases.enforced || crm,
        !purchases.enforced || hotel,
        purchases.enforced,
    )
}

impl<C: Clock + Send + Sync + 'static> CrmService<C> {
    pub async fn identities(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<
        erpx_crm_server::public::identities::CrmIdentitiesHttpResponse,
        Error,
    > {
        use erpx_crm_server::public::identities::{
            CrmIdentitiesActor, PgCrmIdentities, crm_identities,
        };
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                CrmSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let company = configuration.resolve(current)?;
                        let holding = current.holding_id().clone();
                        current.require_permission("commerce.read")?;
                        let now = clock.now();
                        let purchases =
                            workspace_purchases(&mut *connection, &holding, &company, now)
                                .await?;
                        let (crm_purchased, hotel_history, filtered) =
                            identities_access(&purchases);
                        let workspace = current.selection().workspace();
                        let actor = CrmIdentitiesActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            crm_purchased,
                            hotel_history,
                            filtered,
                            expires_at: current.expires_at(),
                        };
                        let mut repository = PgCrmIdentities::new(connection);
                        let view = crm_identities(&actor, &mut repository, now).await?;
                        let data = serde_json::to_value(&view).map_err(|_| unavailable())?;
                        Ok(
                            erpx_crm_server::public::identities::CrmIdentitiesHttpResponse {
                                data,
                                context: serde_json::json!({
                                    "companyId": actor.company_id.as_str()
                                }),
                            },
                        )
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_crm_server::public::identities::CrmIdentitiesHttpBackend for CrmBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_crm_server::public::identities::CrmIdentitiesReadRequest<'a>,
    ) -> erpx_crm_server::public::identities::CrmIdentitiesHttpFuture<
        'a,
        erpx_crm_server::public::identities::CrmIdentitiesHttpResponse,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .identities(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod identities_tests {
    use super::*;
    use erpx_crm_server::public::pipeline::CrmPurchaseControls;

    fn controls(history: bool) -> Option<CrmPurchaseControls> {
        Some(CrmPurchaseControls {
            new_work: history,
            settle_existing: history,
            history,
            revision: "revision-1".to_owned(),
        })
    }

    fn purchases(
        enforced: bool,
        crm: Option<CrmPurchaseControls>,
        hotel: Option<CrmPurchaseControls>,
    ) -> CrmWorkspacePurchases {
        CrmWorkspacePurchases {
            enforced,
            crm,
            marketing: None,
            hotel,
        }
    }

    #[test]
    fn billing_disabled_keeps_unfiltered_identified_access() {
        let access = identities_access(&CrmWorkspacePurchases::billing_disabled());
        assert_eq!(access, (true, true, false));
    }

    #[test]
    fn enforced_history_decides_purchase_and_hotel_flags() {
        let access = identities_access(&purchases(true, controls(true), controls(false)));
        assert_eq!(access, (true, false, true));
        let access = identities_access(&purchases(true, controls(false), controls(true)));
        assert_eq!(access, (false, true, true));
    }

    #[test]
    fn enforced_missing_control_fails_closed() {
        let access = identities_access(&purchases(true, None, None));
        assert_eq!(access, (false, false, true));
    }
}

#[cfg(test)]
mod configuration_tests {
    use super::*;

    fn company(value: &str) -> CompanyId {
        CompanyId::new(value).unwrap()
    }

    fn many(count: usize) -> BTreeSet<CompanyId> {
        (0..count)
            .map(|i| company(&format!("local-co-{i}")))
            .collect()
    }

    fn selected_headers(company: &str) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "1"),
        ] {
            headers.insert(
                name.parse::<HeaderName>().unwrap(),
                value.parse::<HeaderValue>().unwrap(),
            );
        }
        headers
    }

    #[test]
    fn allows_selected_company_in_same_holding_only() {
        let holding = HoldingId::new("h001").unwrap();
        let other = HoldingId::new("h002").unwrap();
        let configuration = CrmConfiguration::with_companies(holding.clone(), many(257));
        assert!(configuration.allows(&holding, &company("local-co-0")));
        assert!(configuration.allows(&holding, &company("local-co-256")));
        assert!(!configuration.allows(&holding, &company("local-co-257")));
        assert!(!configuration.allows(&other, &company("local-co-0")));
        let empty = CrmConfiguration::with_companies(holding.clone(), BTreeSet::new());
        assert!(!empty.allows(&holding, &company("local-co-0")));
        assert_eq!(configuration.company(), None);
        let sole = CrmConfiguration::new(holding.clone(), company("local-co-0"));
        assert_eq!(sole.company().map(CompanyId::as_str), Some("local-co-0"));
        assert_eq!(sole.companies().len(), 1);
        assert_eq!(sole.holding(), &holding);
    }

    #[test]
    fn resolve_read_uses_selected_actor_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = CrmConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-256");
        let request = configuration.resolve_read(&headers, None, None).unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-256");
        assert!(request.expected.is_some());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_nonmember_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = CrmConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-999");
        let error = configuration
            .resolve_read(&headers, None, None)
            .unwrap_err();
        assert_eq!(error.code, "CRM_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn resolve_read_without_selection_fails_closed_on_multiple_companies() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = CrmConfiguration::with_companies(holding, many(2));
        let error = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap_err();
        assert_eq!(error.code, "CRM_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn resolve_read_without_selection_uses_sole_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = CrmConfiguration::new(holding, company("local-co-0"));
        let request = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-0");
        assert!(request.expected.is_none());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_partial_selection() {
        use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};
        let holding = HoldingId::new("h001").unwrap();
        let configuration = CrmConfiguration::new(holding, company("local-co-0"));
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-erpx-context-company".parse::<HeaderName>().unwrap(),
            "local-co-0".parse::<HeaderValue>().unwrap(),
        );
        let error = configuration
            .resolve_read(&headers, None, None)
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn verify_request_keeps_scope_error_contract() {
        fn request(company: &str) -> HoldingWorkspaceRequest {
            HoldingWorkspaceRequest {
                company_id: CompanyId::new(company).unwrap(),
                branch_slug: None,
                department_slug: None,
                expected: None,
                mutation: true,
            }
        }
        let holding = HoldingId::new("h001").unwrap();
        let multi = CrmConfiguration::with_companies(
            holding.clone(),
            BTreeSet::from([company("company-1"), company("company-2")]),
        );
        let error = multi
            .verify_request(&request("company-1"))
            .unwrap_err();
        assert_eq!(error.code, "CRM_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let sole = CrmConfiguration::new(holding.clone(), company("company-1"));
        assert!(sole.verify_request(&request("company-1")).is_ok());
        let error = sole.verify_request(&request("company-2")).unwrap_err();
        assert_eq!(error.code, "CRM_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }
}
