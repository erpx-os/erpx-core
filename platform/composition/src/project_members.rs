//! Composition backend for the native Projects member roster.
use crate::business_http::BusinessScopeSlugs;
use crate::project_read::{
    package_required, require_projects_wbs_history, scope_required, verified_project_actor,
};
use erpx_commercial_server::public::purchases::{
    CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::{
    AccountPolicy, SystemAccountClock, effective_authority::HoldingWorkAuthorizer,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId};
use erpx_projects_server::public::project_members::{
    PgProjectMembers, ProjectMemberScope, ProjectMembers, read_project_members,
};
use erpx_projects_server::public::project_members_http::{
    ProjectMemberHttpBackend, ProjectMemberHttpFuture, ProjectMemberHttpRequest,
    ProjectMemberHttpTarget,
};
use erpx_projects_server::public::project_read::{
    PgProjectRead, ProjectReadScope, not_found, read_visible_project,
};
use std::collections::BTreeSet;
use std::sync::Arc;

pub struct ProjectMemberBackend {
    pool: DatabasePool,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    companies: Arc<BTreeSet<CompanyId>>,
    catalogue: Option<Arc<CommercialCatalogue>>,
    purchase_mode: Option<PackageEnforcementMode>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl ProjectMemberBackend {
    pub fn new(
        pool: DatabasePool,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding_id: HoldingId,
        companies: Arc<BTreeSet<CompanyId>>,
    ) -> Self {
        Self {
            pool,
            policy,
            scopes,
            authorizer,
            holding_id,
            companies,
            catalogue: current_package_catalogue().map(Arc::new).ok(),
            purchase_mode: crate::projects::project_actuals_purchase_mode().ok(),
            clock: Arc::new(SystemAccountClock),
        }
    }

    pub fn with_purchase_gate(
        mut self,
        catalogue: Arc<CommercialCatalogue>,
        purchase_mode: PackageEnforcementMode,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        self.catalogue = Some(catalogue);
        self.purchase_mode = Some(purchase_mode);
        self.clock = clock;
        self
    }

    async fn require_purchase(&self, company: &str) -> Result<(), BusinessError> {
        let Some(purchase_mode) = self.purchase_mode else {
            return Err(package_required());
        };
        if purchase_mode == PackageEnforcementMode::Disabled {
            return Ok(());
        }
        let Some(catalogue) = &self.catalogue else {
            return Err(package_required());
        };
        require_projects_wbs_history(
            &self.pool,
            &self.holding_id,
            company,
            catalogue.clone(),
            purchase_mode,
            self.clock.now(),
        )
        .await
    }

    async fn recheck(
        &self,
        request: &ProjectMemberHttpRequest<'_>,
        company: &CompanyId,
        user: &str,
    ) -> Result<(), BusinessError> {
        self.require_purchase(company.as_str()).await?;
        let (current_company, current_user, _) = verified_project_actor(
            &self.policy,
            &*self.scopes,
            &self.authorizer,
            &self.holding_id,
            company,
            request.host,
            request.headers,
        )
        .await?;
        if current_company != company.as_str() || current_user != user {
            return Err(scope_required());
        }
        Ok(())
    }
}

impl ProjectMemberHttpBackend for ProjectMemberBackend {
    fn read<'a>(
        &'a self,
        request: ProjectMemberHttpRequest<'a>,
    ) -> ProjectMemberHttpFuture<'a, ProjectMembers> {
        Box::pin(async move {
            let company = CompanyId::new(request.company).map_err(|_| scope_required())?;
            if !self.companies.contains(&company) {
                return Err(scope_required());
            }
            let (derived_company, user, can_write_records) = verified_project_actor(
                &self.policy,
                &*self.scopes,
                &self.authorizer,
                &self.holding_id,
                &company,
                request.host,
                request.headers,
            )
            .await?;
            self.require_purchase(&derived_company).await?;
            let visible = ProjectReadScope::new(&derived_company, &user, request.project_id)?
                .with_can_write_records(can_write_records);
            let repository = PgProjectRead::new(self.pool.clone());
            if read_visible_project(&visible, &repository).await?.is_none() {
                return Err(not_found());
            }
            let scope = ProjectMemberScope::new(&derived_company, request.project_id)?
                .with_viewer(&user, can_write_records);
            let members = PgProjectMembers::new(self.pool.clone());
            let roster = read_project_members(&scope, &members).await?;
            self.recheck(&request, &company, &user).await?;
            if read_visible_project(&visible, &repository).await?.is_none() {
                return Err(not_found());
            }
            Ok(roster)
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub fn target(
    host: String,
    holding_slug: String,
    pool: DatabasePool,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    companies: Arc<BTreeSet<CompanyId>>,
) -> ProjectMemberHttpTarget {
    ProjectMemberHttpTarget {
        origin: format!("https://{host}"),
        host,
        holding_slug,
        backend: Arc::new(ProjectMemberBackend::new(
            pool,
            policy,
            scopes,
            authorizer,
            holding_id,
            companies,
        )),
    }
}
