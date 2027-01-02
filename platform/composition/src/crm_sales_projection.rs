//! Native CRM sales-projection read assembly.
//!
//! Current Account/Holding authority stays with the selected coordinator; the
//! owner application selects the purchase tier and the owner port supplies
//! the rows. This module owns the one serializable Holding unit, the current
//! IAM scope and the `sales.crm` enforcement switch. No business rule lives
//! here. The owner GET router is mounted by the lead on the private gateway
//! with the exact registered Holding targets.
use crate::business_http::BusinessScopeSlugs;
use crate::crm::CrmConfiguration;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, lock_commercial_authority_sources,
};
use erpx_crm_server::public::sales_projection::{
    PgSalesProjection, SalesOpenOpportunities, SalesOpportunityCounts, SalesProjectionActor,
    SalesProjectionHttpBackend, SalesProjectionHttpFuture, SalesProjectionHttpResponse,
    SalesProjectionHttpTarget, crm_sales_open_opportunities, crm_sales_opportunity_counts,
    sales_projection_http_router,
};
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
    WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::{HoldingWorkspaceRequest, WorkScopeKind};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeSet;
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
        "CRM_SALES_PROJECTION_UNAVAILABLE",
        "The CRM sales projection is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct CrmSalesProjectionSources;

impl HoldingWorkSourcePreparation for CrmSalesProjectionSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c)
                .await
                .map_err(business)?;
            sqlx::query(
                "LOCK TABLE public.hr_people,public.hr_engagements,public.assignments, \
                 public.crm_leads,public.crm_opportunities,public.crm_lead_activities, \
                 public.crm_lead_activity_events IN SHARE MODE",
            )
            .execute(&mut *c)
            .await?;
            Ok(())
        })
    }
}

/// Development package switch, identical to the template reader. Disabled
/// keeps the read on the unenforced tier; shadow/enforced select the
/// enforced tier, whose statement carries the purchase binds.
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

#[derive(Clone)]
pub struct CrmSalesProjectionConfiguration {
    registration: CrmConfiguration,
}

impl CrmSalesProjectionConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            registration: CrmConfiguration::new(holding, company),
        }
    }

    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            registration: CrmConfiguration::with_companies(holding, companies),
        }
    }

    pub fn holding(&self) -> &HoldingId {
        self.registration.holding()
    }

    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        self.registration.companies()
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.registration.company()
    }

    pub fn allows(&self, holding: &HoldingId, company: &CompanyId) -> bool {
        self.registration.allows(holding, company)
    }

    fn resolve_read(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        self.registration.resolve_read(headers, branch, department)
    }
}

/// Owned bounded read facts for either sales-projection operation.
#[derive(Clone)]
pub enum CrmSalesProjectionReadFacts {
    Counts(SalesOpportunityCounts),
    Open(SalesOpenOpportunities),
}

pub struct CrmSalesProjectionService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CrmSalesProjectionConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CrmSalesProjectionService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmSalesProjectionConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    /// The owner domain requires only a live selected assignment; the
    /// purchase tier inside the owner unit carries the read distinction.
    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::SelectedAssignment,
            module: None,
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
        let registration = self.configuration.registration.clone();
        move || {
            let mut request = input()?;
            if !registration.companies().contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: erpx_identity_access_server::public::DeviceProof,
        input: Input,
        facts: CrmSalesProjectionReadFacts,
    ) -> Result<SalesProjectionHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let registration = self.configuration.registration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                CrmSalesProjectionSources,
                move |connection, current| {
                    let registration = registration.clone();
                    let clock = clock.clone();
                    let facts = facts.clone();
                    Box::pin(async move {
                        if registration.resolve(current).is_err() {
                            return Err(scope().into());
                        }
                        let now = clock.now();
                        let purchase_enforced =
                            purchase_mode()? != PackageEnforcementMode::Disabled;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let actor = SalesProjectionActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            purchase_enforced,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            expires_at: current.expires_at(),
                        };
                        let mut repository = PgSalesProjection::new(connection);
                        let data = match &facts {
                            CrmSalesProjectionReadFacts::Counts(counts) => {
                                let rows = crm_sales_opportunity_counts(
                                    &actor,
                                    counts,
                                    &mut repository,
                                    now,
                                )
                                .await?;
                                serde_json::to_value(rows).map_err(|_| unavailable())?
                            }
                            CrmSalesProjectionReadFacts::Open(open) => {
                                let rows = crm_sales_open_opportunities(
                                    &actor,
                                    open,
                                    &mut repository,
                                    now,
                                )
                                .await?;
                                serde_json::to_value(rows).map_err(|_| unavailable())?
                            }
                        };
                        Ok(SalesProjectionHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct CrmSalesProjectionBackend<C> {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CrmSalesProjectionService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CrmSalesProjectionBackend<C> {
    pub fn new(
        policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CrmSalesProjectionService<C>>,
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
    ) -> Result<
        (
            erpx_identity_access_server::public::DeviceProof,
            HoldingWorkspaceRequest,
        ),
        BusinessError,
    > {
        use erpx_identity_access_server::public::RequestAudience;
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

impl<C: Clock + Send + Sync + 'static> SalesProjectionHttpBackend
    for CrmSalesProjectionBackend<C>
{
    fn opportunity_counts<'a>(
        &'a self,
        request: erpx_crm_server::public::sales_projection::SalesOpportunityCountsReadRequest<'a>,
    ) -> SalesProjectionHttpFuture<'a, SalesProjectionHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let facts = CrmSalesProjectionReadFacts::Counts(SalesOpportunityCounts {
                company_id: request.facts.company_id.clone(),
                branch_id: request.facts.branch_id.clone(),
                department_id: request.facts.department_id.clone(),
                customer_ids: request.facts.customer_ids.clone(),
            });
            self.service
                .read(request.host, proof, move || Ok(selection), facts)
                .await
                .map_err(business)
        })
    }

    fn open_opportunities<'a>(
        &'a self,
        request: erpx_crm_server::public::sales_projection::SalesOpenOpportunitiesReadRequest<'a>,
    ) -> SalesProjectionHttpFuture<'a, SalesProjectionHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let facts = CrmSalesProjectionReadFacts::Open(SalesOpenOpportunities {
                company_id: request.facts.company_id.clone(),
                branch_id: request.facts.branch_id.clone(),
                department_id: request.facts.department_id.clone(),
                customer_id: request.facts.customer_id.clone(),
            });
            self.service
                .read(request.host, proof, move || Ok(selection), facts)
                .await
                .map_err(business)
        })
    }
}

/// Build the owner GET router for one registered Holding.
#[allow(dead_code)]
pub fn crm_sales_projection_router(
    targets: Vec<SalesProjectionHttpTarget>,
) -> Result<Router, BusinessError> {
    sales_projection_http_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn company(value: &str) -> CompanyId {
        CompanyId::new(value).unwrap()
    }

    #[test]
    fn configuration_delegates_registration() {
        let holding = HoldingId::new("h001").unwrap();
        let sole = CrmSalesProjectionConfiguration::new(holding.clone(), company("company-1"));
        assert_eq!(sole.holding(), &holding);
        assert_eq!(sole.company().map(CompanyId::as_str), Some("company-1"));
        assert_eq!(sole.companies().len(), 1);
        assert!(sole.allows(&holding, &company("company-1")));
        assert!(!sole.allows(&holding, &company("company-2")));
        assert!(!sole.allows(&HoldingId::new("h002").unwrap(), &company("company-1")));
        let multi = CrmSalesProjectionConfiguration::with_companies(
            holding.clone(),
            BTreeSet::from([company("company-1"), company("company-2")]),
        );
        assert_eq!(multi.company(), None);
        assert_eq!(multi.companies().len(), 2);
        assert!(multi.allows(&holding, &company("company-2")));
        assert!(!multi.allows(&holding, &company("company-3")));
        let empty =
            CrmSalesProjectionConfiguration::with_companies(holding.clone(), BTreeSet::new());
        assert_eq!(empty.company(), None);
        assert!(!empty.allows(&holding, &company("company-1")));
    }
}
