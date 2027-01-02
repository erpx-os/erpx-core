//! Native CRM collaboration-lead read assembly.
//!
//! Current Account/Holding authority stays with the selected coordinator; the
//! owner application enforces the actor read policy and the owner port
//! supplies the single `{lead_id}` row. This module owns the one
//! serializable Holding unit and the current IAM scope. No business rule
//! lives here. The owner GET router is mounted by the lead on the private
//! gateway with the exact registered Holding targets.
use crate::business_http::BusinessScopeSlugs;
use crate::crm::CrmConfiguration;
use erpx_commercial_server::public::purchases::lock_commercial_authority_sources;
use erpx_crm_server::public::collaboration_lead::{
    CollaborationLeadActor, CollaborationLeadHttpBackend, CollaborationLeadHttpFuture,
    CollaborationLeadHttpResponse, CollaborationLeadHttpTarget, PgCollaborationLead,
    collaboration_lead_http_router, crm_collaboration_notification_lead,
};
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
    WorkAuthorizationRequest,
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
        "CRM_COLLABORATION_LEAD_UNAVAILABLE",
        "The CRM collaboration lead is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct CrmCollaborationLeadSources;

impl HoldingWorkSourcePreparation for CrmCollaborationLeadSources {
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
pub struct CrmCollaborationLeadConfiguration {
    registration: CrmConfiguration,
}

impl CrmCollaborationLeadConfiguration {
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

pub struct CrmCollaborationLeadService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CrmCollaborationLeadConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CrmCollaborationLeadService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmCollaborationLeadConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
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
        record_id: String,
    ) -> Result<CollaborationLeadHttpResponse, Error>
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
                CrmCollaborationLeadSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let record_id = record_id.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = CollaborationLeadActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: current
                                .selection()
                                .workspace()
                                .company_id
                                .clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let now = clock.now();
                        let mut repository = PgCollaborationLead::new(connection);
                        let row = crm_collaboration_notification_lead(
                            &actor,
                            &record_id,
                            &mut repository,
                            now,
                        )
                        .await?;
                        let data = serde_json::to_value(row).map_err(|_| unavailable())?;
                        Ok(CollaborationLeadHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct CrmCollaborationLeadBackend<C> {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CrmCollaborationLeadService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CrmCollaborationLeadBackend<C> {
    pub fn new(
        policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CrmCollaborationLeadService<C>>,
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

impl<C: Clock + Send + Sync + 'static> CollaborationLeadHttpBackend
    for CrmCollaborationLeadBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_crm_server::public::collaboration_lead::CollaborationLeadReadRequest<'a>,
    ) -> CollaborationLeadHttpFuture<'a, CollaborationLeadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let record_id = request.record_id.to_owned();
            self.service
                .read(request.host, proof, move || Ok(selection), record_id)
                .await
                .map_err(business)
        })
    }
}

/// Build the owner GET router for one registered Holding.
#[allow(dead_code)]
pub fn crm_collaboration_lead_router(
    targets: Vec<CollaborationLeadHttpTarget>,
) -> Result<Router, BusinessError> {
    collaboration_lead_http_router(targets)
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
        let sole = CrmCollaborationLeadConfiguration::new(holding.clone(), company("company-1"));
        assert_eq!(sole.holding(), &holding);
        assert_eq!(sole.company().map(CompanyId::as_str), Some("company-1"));
        assert_eq!(sole.companies().len(), 1);
        assert!(sole.allows(&holding, &company("company-1")));
        assert!(!sole.allows(&holding, &company("company-2")));
        assert!(!sole.allows(&HoldingId::new("h002").unwrap(), &company("company-1")));
        let multi = CrmCollaborationLeadConfiguration::with_companies(
            holding.clone(),
            BTreeSet::from([company("company-1"), company("company-2")]),
        );
        assert_eq!(multi.company(), None);
        assert_eq!(multi.companies().len(), 2);
        assert!(multi.allows(&holding, &company("company-2")));
        assert!(!multi.allows(&holding, &company("company-3")));
        let empty =
            CrmCollaborationLeadConfiguration::with_companies(holding.clone(), BTreeSet::new());
        assert_eq!(empty.company(), None);
        assert!(!empty.allows(&holding, &company("company-1")));
    }
}
