//! Composition backend for the native Projects exact-path reads
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_projects_server::public::project_read::{
    PgProjectRead, ProjectMilestones, ProjectReadScope, ProjectRow, not_found,
    read_project_milestones, read_visible_project, read_visible_projects,
};
use erpx_projects_server::public::project_read_http::{
    ProjectReadHttpBackend, ProjectReadHttpFuture, ProjectReadHttpRequest,
};
use sqlx::PgConnection;
use std::sync::Arc;

pub struct ProjectReadBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    holding_id: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    purchase_mode: PackageEnforcementMode,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    company: CompanyId,
}

#[derive(Clone, Copy)]
pub(crate) struct ProjectReadSources;

impl HoldingWorkSourcePreparation for ProjectReadSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

pub(crate) fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PROJECTS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found_error() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub(crate) fn unavailable_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECTS_UNAVAILABLE",
        "The Projects workspace is unavailable.",
    )
}

pub(crate) async fn verified_project_actor(
    policy: &AccountPolicy,
    scopes: &dyn BusinessScopeSlugs,
    authorizer: &HoldingWorkAuthorizer,
    holding: &HoldingId,
    company: &CompanyId,
    host: &str,
    headers: &HeaderMap,
) -> Result<(String, String, bool), BusinessError> {
    let inbound = parse_inbound_account_request(policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found_error());
    }
    let (branch, department) = scopes.slugs(headers)?;
    if unique_request_header(headers, "x-erpx-context-company")? != Some(company.as_str()) {
        return Err(scope_required());
    }
    let expected = ExpectedWorkSelection {
        revision: unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(scope_required)?
            .parse()
            .map_err(|_| scope_required())?,
        assignment_id: AssignmentId::new(
            unique_request_header(headers, "x-erpx-context-assignment")?
                .ok_or_else(scope_required)?,
        )?,
        assignment_version: unique_request_header(headers, "x-erpx-context-assignment-version")?
            .ok_or_else(scope_required)?
            .parse()
            .map_err(|_| scope_required())?,
    };
    let input = HoldingWorkspaceRequest {
        company_id: company.clone(),
        branch_slug: branch,
        department_slug: department,
        expected: Some(expected),
        mutation: false,
    };
    let holding_check = holding.clone();
    let company_check = company.clone();
    authorizer
        .execute_with_sources_deferred(
            host,
            inbound.into_proof(),
            move || Ok(input),
            WorkAuthorizationRequest {
                permission: "records.read".into(),
                module: Some("projects".into()),
                destination: "projects".into(),
                api: true,
            },
            ProjectReadSources,
            move |_connection, current| {
                let holding_check = holding_check.clone();
                let company_check = company_check.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding_check
                        || current.selection().workspace().company_id != company_check
                    {
                        return Err(scope_required().into());
                    }
                    current.require_permission("records.read")?;
                    Ok((
                        company_check.as_str().to_owned(),
                        current.user_id().as_str().to_owned(),
                        current.has_permission("records.write"),
                    ))
                })
            },
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable_error(),
        })
}

pub(crate) async fn rendered_project_actor(
    policy: &AccountPolicy,
    scopes: &dyn BusinessScopeSlugs,
    authorizer: &HoldingWorkAuthorizer,
    holding: &HoldingId,
    company: &CompanyId,
    host: &str,
    headers: &HeaderMap,
) -> Result<(String, String, bool), BusinessError> {
    let inbound = parse_inbound_account_request(policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found_error());
    }
    let (branch, department) = scopes.slugs(headers)?;
    let input = CapturedHoldingMutation::capture(headers, branch, department)
        .resolve_read(company.clone())?;
    let holding_check = holding.clone();
    let company_check = company.clone();
    authorizer
        .execute_with_sources_deferred(
            host,
            inbound.into_proof(),
            move || Ok(input),
            WorkAuthorizationRequest {
                permission: "records.read".into(),
                module: Some("projects".into()),
                destination: "projects".into(),
                api: true,
            },
            ProjectReadSources,
            move |_connection, current| {
                let holding_check = holding_check.clone();
                let company_check = company_check.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding_check
                        || current.selection().workspace().company_id != company_check
                    {
                        return Err(scope_required().into());
                    }
                    current.require_permission("records.read")?;
                    Ok((
                        company_check.as_str().to_owned(),
                        current.user_id().as_str().to_owned(),
                        current.has_permission("records.write"),
                    ))
                })
            },
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable_error(),
        })
}

pub(crate) fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This Project work requires its purchased capability or retained history.",
    )
}

pub(crate) async fn require_projects_wbs_history(
    pool: &DatabasePool,
    holding_id: &HoldingId,
    company: &str,
    catalogue: Arc<CommercialCatalogue>,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<(), BusinessError> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let company_id = CompanyId::new(company.to_owned())?;
    let holding_id = holding_id.clone();
    let catalogue = catalogue.clone();
    let allowed = PgUnitOfWork::new(pool.clone())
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
    if allowed.unwrap_or(false) {
        Ok(())
    } else {
        Err(package_required())
    }
}

impl ProjectReadBackend {
    pub fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        holding_id: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        purchase_mode: PackageEnforcementMode,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        company: CompanyId,
    ) -> Self {
        Self {
            pool,
            clock,
            holding_id,
            catalogue,
            purchase_mode,
            policy,
            scopes,
            authorizer,
            company,
        }
    }

    fn scope(
        company: &str,
        user: &str,
        project_id: &str,
        can_write_records: bool,
    ) -> Result<ProjectReadScope, BusinessError> {
        Ok(
            ProjectReadScope::new(company, user, project_id)?
                .with_can_write_records(can_write_records),
        )
    }

    pub(crate) async fn authorize_page_read(
        &self,
        host: &str,
        headers: &HeaderMap,
    ) -> Result<(), BusinessError> {
        rendered_project_actor(
            &self.policy,
            &*self.scopes,
            &self.authorizer,
            &self.holding_id,
            &self.company,
            host,
            headers,
        )
        .await?;
        Ok(())
    }

    async fn verified_actor(
        &self,
        request: &ProjectReadHttpRequest<'_>,
    ) -> Result<(String, String, bool), BusinessError> {
        verified_project_actor(
            &self.policy,
            &*self.scopes,
            &self.authorizer,
            &self.holding_id,
            &self.company,
            request.host,
            request.headers,
        )
        .await
    }

    async fn require_wbs_history(&self, company: &str) -> Result<(), BusinessError> {
        require_projects_wbs_history(
            &self.pool,
            &self.holding_id,
            company,
            self.catalogue.clone(),
            self.purchase_mode,
            self.clock.now(),
        )
        .await
    }

    async fn recheck(
        &self,
        request: &ProjectReadHttpRequest<'_>,
        company: &str,
        user: &str,
    ) -> Result<bool, BusinessError> {
        self.require_wbs_history(company).await?;
        let (current_company, current_user, can_write_records) =
            self.verified_actor(request).await?;
        if current_company != company || current_user != user {
            return Err(scope_required());
        }
        Ok(can_write_records)
    }
}

impl ProjectReadHttpBackend for ProjectReadBackend {
    fn list_projects<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, Vec<ProjectRow>> {
        Box::pin(async move {
            let (company, user, can_write_records) = self.verified_actor(&request).await?;
            self.require_wbs_history(&company).await?;
            let repository = PgProjectRead::new(self.pool.clone());
            let _first =
                read_visible_projects(&company, &user, can_write_records, &repository).await?;
            let can_write_records = self.recheck(&request, &company, &user).await?;
            let rows =
                read_visible_projects(&company, &user, can_write_records, &repository).await?;
            Ok(rows)
        })
    }

    fn read_project<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, ProjectRow> {
        Box::pin(async move {
            let (company, user, can_write_records) = self.verified_actor(&request).await?;
            self.require_wbs_history(&company).await?;
            let scope = Self::scope(
                &company,
                &user,
                request.project_id.unwrap_or_default(),
                can_write_records,
            )?;
            let repository = PgProjectRead::new(self.pool.clone());
            read_visible_project(&scope, &repository)
                .await?
                .ok_or_else(not_found)?;
            let can_write_records = self.recheck(&request, &company, &user).await?;
            let scope = Self::scope(
                &company,
                &user,
                request.project_id.unwrap_or_default(),
                can_write_records,
            )?;
            read_visible_project(&scope, &repository)
                .await?
                .ok_or_else(not_found)
        })
    }

    fn list_milestones<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, ProjectMilestones> {
        Box::pin(async move {
            let (company, user, can_write_records) = self.verified_actor(&request).await?;
            self.require_wbs_history(&company).await?;
            let scope = Self::scope(
                &company,
                &user,
                request.project_id.unwrap_or_default(),
                can_write_records,
            )?;
            let repository = PgProjectRead::new(self.pool.clone());
            read_project_milestones(&scope, &repository, self.clock.now()).await?;
            let can_write_records = self.recheck(&request, &company, &user).await?;
            let scope = Self::scope(
                &company,
                &user,
                request.project_id.unwrap_or_default(),
                can_write_records,
            )?;
            read_project_milestones(&scope, &repository, self.clock.now()).await
        })
    }
}
