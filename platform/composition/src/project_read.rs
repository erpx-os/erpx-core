//! Composition backend for the native Projects exact-path reads
//! (list / detail / milestones). Session company/user arrive on the
//! request from the crate router's context headers; the owner SQL runs
//! through `PgProjectRead` on the Holding pool. Purchase admission
//! (`projects.wbs` retained history) is enforced here, before any read,
//! mirroring the mode-aware WBS gate in `projects.rs`.
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_projects_server::public::project_read::{
    PgProjectRead, ProjectReadScope, ProjectRow, not_found, read_project_milestones,
    read_visible_project, read_visible_projects,
};
use erpx_projects_server::public::project_read_http::{
    ProjectReadHttpBackend, ProjectReadHttpFuture, ProjectReadHttpRequest,
};
use erpx_projects_server::public::project_wbs::MilestoneRow;
use std::sync::Arc;

pub struct ProjectReadBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    holding_id: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    purchase_mode: PackageEnforcementMode,
}

fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This Project work requires its purchased capability or retained history.",
    )
}

impl ProjectReadBackend {
    pub fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        holding_id: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        purchase_mode: PackageEnforcementMode,
    ) -> Self {
        Self {
            pool,
            clock,
            holding_id,
            catalogue,
            purchase_mode,
        }
    }

    fn scope(request: &ProjectReadHttpRequest<'_>) -> Result<ProjectReadScope, BusinessError> {
        ProjectReadScope::new(
            request.company,
            request.user,
            request.project_id.unwrap_or_default(),
        )
    }

    async fn require_wbs_history(&self, company: &str) -> Result<(), BusinessError> {
        if self.purchase_mode == PackageEnforcementMode::Disabled {
            return Ok(());
        }
        let company_id = CompanyId::new(company.to_owned())?;
        let holding_id = self.holding_id.clone();
        let catalogue = self.catalogue.clone();
        let mode = self.purchase_mode;
        let now = self.clock.now();
        let allowed = PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let holding_id = holding_id.clone();
                let company_id = company_id.clone();
                let catalogue = catalogue.clone();
                Box::pin(async move {
                    let mut reader = PgCompanyPurchaseReader::new(
                        holding_id,
                        company_id,
                        connection,
                        &catalogue,
                    );
                    let inspection = reader
                        .inspect(
                            &PurchaseRequest {
                                capabilities: vec!["projects.wbs".to_owned()],
                                purpose: CapabilityPurpose::History,
                                mode,
                            },
                            now,
                        )
                        .await?;
                    Ok(inspection.access.iter().any(|entry| {
                        entry.capability == "projects.wbs" && entry.allowed_by_mode
                    }))
                })
            })
            .await;
        // Fail closed: any inspection or transaction failure refuses.
        if allowed.unwrap_or(false) {
            Ok(())
        } else {
            Err(package_required())
        }
    }
}

impl ProjectReadHttpBackend for ProjectReadBackend {
    fn list_projects<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, Vec<ProjectRow>> {
        Box::pin(async move {
            self.require_wbs_history(request.company).await?;
            let repository = PgProjectRead::new(self.pool.clone());
            read_visible_projects(request.company, request.user, &repository).await
        })
    }

    fn read_project<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, ProjectRow> {
        Box::pin(async move {
            self.require_wbs_history(request.company).await?;
            let scope = Self::scope(&request)?;
            let repository = PgProjectRead::new(self.pool.clone());
            read_visible_project(&scope, &repository)
                .await?
                .ok_or_else(not_found)
        })
    }

    fn list_milestones<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, Vec<MilestoneRow>> {
        Box::pin(async move {
            self.require_wbs_history(request.company).await?;
            let scope = Self::scope(&request)?;
            let repository = PgProjectRead::new(self.pool.clone());
            read_project_milestones(&scope, &repository, self.clock.now()).await
        })
    }
}
