//! Native Projects read assembly. Current Account/Holding authority remains
//! with the selected coordinator; owner ports supply the bounded WBS read.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest,
};
use erpx_files_server::public::canonical_original::{LocalOriginalStore, OriginalByteStore};
use erpx_files_server::public::field_visit_upload::LocalFieldQuarantineWriter;
use erpx_files_server::public::project_attachment::{
    PROJECT_ATTACHMENT_PURPOSES, ProjectAttachmentContentVariant,
    bind_project_attachment_with_current_facts, project_attachment_bound_manifest,
    project_attachment_content, project_attachment_link_ids,
    project_attachment_link_status, project_attachment_link_status_by_link,
    project_attachment_link_target_id, project_attachment_links, project_attachment_links_by_set,
    project_attachment_set_facts,
    project_attachment_sets,
};
use erpx_files_server::public::project_attachment_intake::{
    CompleteProject, ProjectAttachmentFileRequest, ProjectAttachmentIntakeAvailability,
    ProjectAttachmentSetRequest, ReserveProject, complete_project_attachment_upload,
    create_project_attachment_set, project_attachment_upload_status,
    reserve_project_attachment_file,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_people_payroll_server::public::staff_facts as people_staff_facts;
use erpx_projects_server::public::native_lane_27::{
    ActualsScope, read_selected_cost_allocations, read_selected_visible_project,
    read_selected_work_logs,
};
use erpx_projects_server::public::project_actuals::{
    CostSourceRow, CreateCostAllocationCommand, DecideCostAllocationCommand, DecideWorkLogCommand,
    PgProjectActualsCommands, ProjectActualsActor, SaveWorkLogCommand, create_cost_allocation,
    decide_cost_allocation, decide_work_log, list_cost_sources, save_work_log,
};
use erpx_projects_server::public::project_actuals_http::{
    ProjectActualsHttpBackend, ProjectActualsHttpFuture, ProjectActualsHttpResponse, ProjectCostAllocationDecisionHttpRequest,
    ProjectCostAllocationHttpRequest, ProjectWorkLogDecisionHttpRequest, ProjectWorkLogHttpRequest,
};
use erpx_projects_server::public::project_attachment::{
    PROJECT_ATTACHMENT_BIND_OPERATION, PgProjectAttachmentCommandReceipts, ProjectAttachmentActor,
    ProjectAttachmentBindingCommand, ProjectAttachmentBoundLink, ProjectAttachmentCommandReceipt,
    ProjectAttachmentReceiptPlan, attachment_invalid, attachment_set_changed, attachment_set_empty,
    attachment_set_locked, attachment_set_not_found, project_attachment_authority_json,
    project_attachment_command_receipt, project_attachment_fingerprint,
    replay_project_attachment_binding,
};
use erpx_projects_server::public::project_attachment_http::{
    ProjectAttachmentBindHttpBackend, ProjectAttachmentBindHttpRequest,
    ProjectAttachmentHttpFuture, ProjectAttachmentHttpResponse, ProjectAttachmentHttpTarget,
    project_attachment_router,
};
use erpx_projects_server::public::project_attachment_intake_http::{
    ProjectAttachmentCompleteHttpRequest, ProjectAttachmentFileBody,
    ProjectAttachmentIntakeHttpBackend, ProjectAttachmentIntakeHttpFuture,
    ProjectAttachmentIntakeHttpResponse, ProjectAttachmentReserveHttpRequest,
    ProjectAttachmentSetBody, ProjectAttachmentSetCreateHttpRequest,
    ProjectAttachmentUploadStatusHttpRequest,
};
use erpx_projects_server::public::project_attachment_read_http::{
    ProjectAttachmentContentHttpResponse, ProjectAttachmentReadContentByLinkHttpRequest,
    ProjectAttachmentReadContentHttpRequest, ProjectAttachmentReadHttpBackend,
    ProjectAttachmentReadHttpFuture, ProjectAttachmentReadHttpResponse, ProjectAttachmentReadLinksBySetHttpRequest,
    ProjectAttachmentReadLinksHttpRequest, ProjectAttachmentReadSetsHttpRequest,
    ProjectAttachmentReadStatusByLinkHttpRequest, ProjectAttachmentReadStatusHttpRequest,
};
use erpx_projects_server::public::project_commands::{
    PgProjectMilestoneCommands, ProjectCommandActor, SaveMilestoneCommand,
    TransitionMilestoneCommand, save_milestone, transition_milestone,
};
use erpx_projects_server::public::project_commands_http::{
    ProjectCommandHttpFuture, ProjectCommandHttpResponse, ProjectMilestoneCommandHttpBackend,
    ProjectMilestoneSaveHttpRequest, ProjectMilestoneTransitionHttpRequest,
};
use erpx_projects_server::public::project_graph::{
    PgProjectGraphRead, ProjectGraphActor, project_graph,
};
use erpx_projects_server::public::project_graph_http::{
    ProjectGraphHttpBackend, ProjectGraphHttpFuture, ProjectGraphHttpRequest,
    ProjectGraphHttpResponse,
};
use erpx_projects_server::public::project_save::{
    PgProjectSaveCommands, ProjectSavePurchase, SaveProjectActor, SaveProjectCommand, save_project,
};
use erpx_projects_server::public::project_save_http::{
    ProjectSaveHttpBackend, ProjectSaveHttpFuture, ProjectSaveHttpRequest, ProjectSaveHttpResponse,
};
use erpx_projects_server::public::project_structure::{
    PgProjectStructureCommands, ProjectStructureActor, ProjectStructureCommand,
    execute_structure_command,
};
use erpx_projects_server::public::project_structure_http::{
    ProjectStructureHttpBackend, ProjectStructureHttpFuture, ProjectStructureHttpRequest,
    ProjectStructureHttpResponse,
};
use erpx_projects_server::public::project_wbs::PgProjectWbsRead;
use erpx_projects_server::public::project_wbs::{ProjectReadActor, project_wbs};
use erpx_projects_server::public::project_wbs_http::{
    ProjectWbsHttpBackend, ProjectWbsHttpFuture, ProjectWbsHttpRequest, ProjectWbsHttpResponse,
    ProjectWbsHttpTarget, projects_router,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, DecimalAmount, FailureKind,
    HoldingId, RecordId, TimestampMillis,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PROJECTS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECTS_UNAVAILABLE",
        "The Projects workspace is unavailable.",
    )
}

fn finance_cost_sources_unavailable(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The native Projects actuals service is unavailable.",
    )
}

fn finance_cost_source_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte))
}

fn finance_cost_sources_project_id(
    query: Option<&str>,
    origin: Result<Option<&str>, BusinessError>,
    registered_origin: &str,
) -> Result<String, BusinessError> {
    let invalid = || finance_cost_sources_unavailable("PROJECT_ACTUALS_LANE27_REQUEST_INVALID");
    let mut project_id: Option<String> = None;
    for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        if key != "projectId" {
            continue;
        }
        if project_id.is_some() {
            return Err(invalid());
        }
        project_id = Some(value.into_owned());
    }
    let project_id = project_id
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid(
                "PROJECT_ID_REQUIRED",
                "Select a project for posted cost sources.",
            )
        })?;
    if !finance_cost_source_identifier(&project_id) {
        return Err(invalid());
    }
    if let Some(origin) = origin.map_err(|_| invalid())? {
        let supplied = url::Url::parse(origin).map_err(|_| invalid())?;
        let registered = url::Url::parse(registered_origin).map_err(|_| invalid())?;
        if supplied.scheme() != registered.scheme()
            || (supplied.host_str(), supplied.port()) != (registered.host_str(), registered.port())
            || !supplied.username().is_empty()
            || supplied.password().is_some()
            || supplied.path() != "/"
            || supplied.query().is_some()
            || supplied.fragment().is_some()
        {
            return Err(finance_cost_sources_unavailable("WORK_CONTEXT_CHANGED"));
        }
    }
    Ok(project_id)
}

fn validate_finance_cost_source(row: &CostSourceRow) -> Result<(), BusinessError> {
    let date = row.entry_date.as_bytes();
    if [&row.source_line_id, &row.journal_id, &row.account_id]
        .into_iter()
        .any(|id| !finance_cost_source_identifier(id))
        || date.len() != 10
        || date.iter().enumerate().any(|(index, byte)| {
            if matches!(index, 4 | 7) {
                *byte != b'-'
            } else {
                !byte.is_ascii_digit()
            }
        })
        || row.currency.len() > 16
        || [&row.journal_number, &row.account_code, &row.account_name]
            .into_iter()
            .any(|value| value.len() > 4096)
        || [&row.debit_minor, &row.remaining_minor]
            .into_iter()
            .any(|value| value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(finance_cost_sources_unavailable(
            "PROJECT_ACTUALS_LANE27_RESPONSE_INVALID",
        ));
    }
    Ok(())
}

struct ProjectContentStore<'a>(Option<&'a LocalOriginalStore>);

impl OriginalByteStore for ProjectContentStore<'_> {
    async fn read_verified(
        &self, key: &str, size: usize, checksum: &str, limit: usize,
    ) -> Result<Vec<u8>, BusinessError> {
        let store = self.0.ok_or_else(unavailable)?;
        store.read_verified(key, size, checksum, limit).await
    }
}

async fn project_attachment_read_actor(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
) -> Result<ProjectAttachmentActor, Error> {
    let active_staff =
        people_staff_facts::active_staff(connection, company.as_str(), current.user_id().as_str())
            .await?
            .is_some();
    Ok(ProjectAttachmentActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: company.clone(),
        branch_id: current.selection().workspace().branch_id.clone(),
        department_id: current.selection().workspace().department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
        active_staff,
        wbs_purchased: false,
    })
}

pub(crate) struct ReadSharedProjectLinkContentInput<'a> {
    pub(crate) company: &'a CompanyId,
    pub(crate) link_id: &'a str,
    pub(crate) variant: ProjectAttachmentContentVariant,
    pub(crate) store: Option<&'a LocalOriginalStore>,
    pub(crate) now: TimestampMillis,
    pub(crate) rendered_context_missing: bool,
}

pub(crate) async fn read_shared_project_link_content(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    input: ReadSharedProjectLinkContentInput<'_>,
) -> Result<Option<ProjectAttachmentContentHttpResponse>, Error> {
    let ReadSharedProjectLinkContentInput {
        company,
        link_id,
        variant,
        store,
        now,
        rendered_context_missing,
    } = input;
    if &current.selection().workspace().company_id != company {
        return Err(scope().into());
    }
    let Some(project_id) =
        project_attachment_link_target_id(connection, company.as_str(), link_id).await?
    else {
        return Ok(None);
    };
    if rendered_context_missing {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before retrying.",
        )
        .into());
    }
    current.require_permission("records.read")?;
    let actor = project_attachment_read_actor(connection, current, company).await?;
    let content = project_attachment_content(
        connection,
        &ProjectContentStore(store),
        &actor,
        &project_id,
        link_id,
        variant,
        now,
    )
    .await?;
    Ok(Some(ProjectAttachmentContentHttpResponse {
        media_type: content.media_type,
        filename: content.filename,
        inline: content.inline,
        body: content.body,
    }))
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

async fn active_staff(
    connection: &mut PgConnection,
    user_id: &str,
    company: &CompanyId,
) -> Result<bool, BusinessError> {
    let value: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM hr_people p JOIN hr_engagements e          ON e.person_id=p.id AND e.company_id=p.company_id          WHERE p.user_id=$1 AND p.company_id=$2 AND p.status='active'            AND p.merged_into_id IS NULL AND e.status='active'            AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')            AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))",
    )
    .bind(user_id)
    .bind(company.as_str())
    .fetch_one(connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(value)
}

#[derive(Clone, Copy)]
struct ProjectsSources;

impl HoldingWorkSourcePreparation for ProjectsSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
struct SelectedActualsReadSources;

impl HoldingWorkSourcePreparation for SelectedActualsReadSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_commercial_server::public::purchases::lock_commercial_authority_sources(c).await?;
            sqlx::query(
                "LOCK TABLE staff_projects,staff_project_members,staff_project_work_logs,staff_project_cost_allocations,finance_journal_lines,finance_journals,finance_accounts IN SHARE MODE NOWAIT",
            ).execute(&mut *c).await?;
            Ok(())
        })
    }
}

pub(crate) fn project_actuals_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_PROJECTS_PACKAGE_ENFORCEMENT").as_deref() {
        Ok("disabled") | Err(std::env::VarError::NotPresent) => PackageEnforcementMode::Disabled,
        Ok("shadow") => PackageEnforcementMode::Shadow,
        Ok("enforced") => PackageEnforcementMode::Enforced,
        _ => return Err(BusinessError::new(
            FailureKind::Unavailable, "PACKAGE_ENFORCEMENT_CONFIGURATION", "Package enforcement is unavailable.",
        )),
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable, "PACKAGE_ENFORCEMENT_ENVIRONMENT", "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

#[derive(Clone)]
pub struct ProjectsConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl ProjectsConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn project_read_actor(current: &AuthorizedWorkContext) -> Result<ProjectReadActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(ProjectReadActor {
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

fn missing_actuals_project(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "PROJECT_NOT_FOUND", message)
}

fn require_actuals_history(
    access: &[erpx_commercial_server::public::purchases::CapabilityAccess],
    capability: &str,
) -> Result<(), BusinessError> {
    if access.iter().any(|entry| entry.capability == capability && entry.allowed_by_mode) {
        return Ok(());
    }
    Err(BusinessError::new(
        FailureKind::Forbidden, "PACKAGE_REQUIRED",
        "This Project work requires its purchased capability or retained history.",
    ))
}

pub(crate) struct BindProjectAttachmentInput<'a> {
    pub(crate) holding: &'a HoldingId,
    pub(crate) company: &'a CompanyId,
    pub(crate) catalogue: &'a CommercialCatalogue,
    pub(crate) set_id: &'a str,
    pub(crate) expected_version: i64,
    pub(crate) key: &'a str,
}

pub struct SaveMilestoneRequest {
    pub project_id: String,
    pub milestone_id: Option<String>,
    pub command: SaveMilestoneCommand,
    pub key: String,
}

pub struct TransitionMilestoneRequest {
    pub project_id: String,
    pub milestone_id: String,
    pub command: TransitionMilestoneCommand,
    pub key: String,
}

pub struct ReserveProjectAttachmentFileRequest {
    pub set_id: String,
    pub body: ProjectAttachmentFileBody,
    pub key: String,
    pub holding_slug: String,
    pub availability: ProjectAttachmentIntakeAvailability,
}

pub struct CompleteProjectAttachmentUploadRequest {
    pub upload_id: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
    pub writer: Arc<LocalFieldQuarantineWriter>,
    pub availability: ProjectAttachmentIntakeAvailability,
}

pub struct DecideWorkLogRequest {
    pub project_id: String,
    pub log_id: String,
    pub command: DecideWorkLogCommand,
    pub key: String,
}

pub struct ProjectsService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: ProjectsConfiguration,
    clock: Arc<C>,
    catalogue: Arc<CommercialCatalogue>,
    pool: erpx_platform_runtime_server::public::postgres::DatabasePool,
}

#[derive(Clone)]
pub enum ProjectAttachmentReadAccess {
    Sets {
        project_id: String,
    },
    Links {
        project_id: String,
        set_id: String,
    },
    LinksBySet {
        set_id: String,
    },
    Status {
        project_id: String,
        link_id: String,
    },
    StatusByLink {
        link_id: String,
    },
    Content {
        project_id: String,
        link_id: String,
        variant: ProjectAttachmentContentVariant,
    },
    ContentByLink {
        link_id: String,
        variant: ProjectAttachmentContentVariant,
    },
}

pub enum ProjectAttachmentReadOutcome {
    Data(ProjectAttachmentReadHttpResponse),
    Content(ProjectAttachmentContentHttpResponse),
}

impl<C: Clock + Send + Sync + 'static> ProjectsService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: ProjectsConfiguration,
        clock: Arc<C>,
        catalogue: Arc<CommercialCatalogue>,
        pool: erpx_platform_runtime_server::public::postgres::DatabasePool,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            catalogue,
            pool,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: Some("projects".into()),
            destination: "projects".into(),
            api: true,
        }
    }

    fn command_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: Some("projects".into()),
            destination: "projects".into(),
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

    pub async fn wbs<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        project_id: String,
    ) -> Result<ProjectWbsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let project_id = project_id.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = project_read_actor(current)?;
                        let now = clock.now();
                        let mode = project_actuals_purchase_mode()?;
                        if mode != PackageEnforcementMode::Disabled {
                            let inspection = PgCompanyPurchaseReader::new(
                                holding.clone(), company.clone(), connection, &catalogue,
                            )
                            .inspect(
                                &PurchaseRequest {
                                    capabilities: vec!["projects.wbs".into()],
                                    purpose: CapabilityPurpose::History,
                                    mode,
                                },
                                now,
                            )
                            .await?;
                            require_actuals_history(&inspection.access, "projects.wbs")?;
                        }
                        let mut repository = PgProjectWbsRead::new(connection);
                        let data = project_wbs(&actor, &mut repository, &project_id, now).await?;
                        Ok(ProjectWbsHttpResponse {
                            data: serde_json::to_value(data).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn graph<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        project_id: String,
    ) -> Result<ProjectGraphHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let project_id = project_id.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor_read = project_read_actor(current)?;
                        let now = clock.now();
                        let can_read_cost_history = if current.has_permission("finance.read") {
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            );
                            let request = PurchaseRequest {
                                capabilities: vec!["projects.costs".into()],
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            };
                            match reader.inspect(&request, now).await {
                                Ok(inspection) => inspection.require_allowed().is_ok(),
                                Err(_) => false,
                            }
                        } else {
                            false
                        };
                        let actor = ProjectGraphActor {
                            read: actor_read,
                            can_read_cost_history,
                        };
                        let mut repository = PgProjectGraphRead::new(connection);
                        let data = project_graph(&actor, &mut repository, &project_id, now).await?;
                        Ok(ProjectGraphHttpResponse {
                            data: serde_json::to_value(data).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Native stored-handoff view read. The owner projection enforces the
    /// same-person and purchase-qualified cost policy on the stored snapshot.
    pub async fn handoffs(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        project_id: String,
    ) -> Result<
        erpx_projects_server::public::project_handoffs_http::HandoffViewHttpResponse,
        Error,
    > {
        use erpx_projects_server::public::project_handoffs::{
            HandoffViewActor, read_handoff_views,
        };
        use erpx_projects_server::public::project_handoffs_read::PgHandoffViews;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        let pool = self.pool.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let project_id = project_id.clone();
                    let pool = pool.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let can_read_costs = if current.has_permission("finance.read") {
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            );
                            let request = PurchaseRequest {
                                capabilities: vec!["projects.costs".into()],
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            };
                            match reader.inspect(&request, now).await {
                                Ok(inspection) => inspection.require_allowed().is_ok(),
                                Err(_) => false,
                            }
                        } else {
                            false
                        };
                        let me = current.user_id().as_str().to_owned();
                        let same_me = me.clone();
                        let actor = HandoffViewActor {
                            can_read_costs,
                            same_person: Arc::new(move |id: &str| id == same_me),
                        };
                        let repository = PgHandoffViews::from_pool(pool);
                        let rows = read_handoff_views(
                            &actor,
                            &repository,
                            company.as_str(),
                            &me,
                            &project_id,
                        )
                        .await?;
                        Ok(
                            erpx_projects_server::public::project_handoffs_http::HandoffViewHttpResponse {
                                data: serde_json::Value::Array(rows),
                                context: context(current),
                            },
                        )
                    })
                },
            )
            .await
    }

    pub async fn save_milestone<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request: SaveMilestoneRequest,
    ) -> Result<ProjectCommandHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let SaveMilestoneRequest {
            project_id,
            milestone_id,
            command,
            key,
        } = request;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let project_id = project_id.clone();
                    let milestone_id = milestone_id.clone();
                    let command = command.clone();
                    let key = key.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let now = clock.now();
                        let active_staff =
                            active_staff(connection, current.user_id().as_str(), &company).await?;
                        let mut reader = PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        );
                        let request = PurchaseRequest {
                            capabilities: vec!["projects.wbs".into()],
                            purpose: CapabilityPurpose::NewWork,
                            mode: PackageEnforcementMode::Enforced,
                        };
                        let wbs_new_work = match reader.inspect(&request, now).await {
                            Ok(inspection) => inspection.require_allowed().is_ok(),
                            Err(_) => false,
                        };
                        let actor = ProjectCommandActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: company.clone(),
                            branch_id: current.selection().workspace().branch_id.clone(),
                            department_id: current.selection().workspace().department_id.clone(),
                            assignment_id: current.selection().assignment().id.as_str().to_owned(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                            active_staff,
                            wbs_new_work,
                            wbs_settle_existing: false,
                        };
                        let mut repository = PgProjectMilestoneCommands::new(connection);
                        let receipt = save_milestone(
                            &actor,
                            &mut repository,
                            &project_id,
                            milestone_id.as_deref(),
                            &command,
                            &key,
                            now,
                        )
                        .await?;
                        Ok(ProjectCommandHttpResponse {
                            data: serde_json::to_value(receipt).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn transition_milestone<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request: TransitionMilestoneRequest,
    ) -> Result<ProjectCommandHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let TransitionMilestoneRequest {
            project_id,
            milestone_id,
            command,
            key,
        } = request;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let project_id = project_id.clone();
                    let milestone_id = milestone_id.clone();
                    let command = command.clone();
                    let key = key.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let now = clock.now();
                        let active_staff =
                            active_staff(connection, current.user_id().as_str(), &company).await?;
                        let mut reader = PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        );
                        let new_request = PurchaseRequest {
                            capabilities: vec!["projects.wbs".into()],
                            purpose: CapabilityPurpose::NewWork,
                            mode: PackageEnforcementMode::Enforced,
                        };
                        let settle_request = PurchaseRequest {
                            capabilities: vec!["projects.wbs".into()],
                            purpose: CapabilityPurpose::SettleExisting,
                            mode: PackageEnforcementMode::Enforced,
                        };
                        let wbs_new_work = match reader.inspect(&new_request, now).await {
                            Ok(inspection) => inspection.require_allowed().is_ok(),
                            Err(_) => false,
                        };
                        let wbs_settle_existing = match reader.inspect(&settle_request, now).await {
                            Ok(inspection) => inspection.require_allowed().is_ok(),
                            Err(_) => false,
                        };
                        let actor = ProjectCommandActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: company.clone(),
                            branch_id: current.selection().workspace().branch_id.clone(),
                            department_id: current.selection().workspace().department_id.clone(),
                            assignment_id: current.selection().assignment().id.as_str().to_owned(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                            active_staff,
                            wbs_new_work,
                            wbs_settle_existing,
                        };
                        let mut repository = PgProjectMilestoneCommands::new(connection);
                        let receipt = transition_milestone(
                            &actor,
                            &mut repository,
                            &project_id,
                            &milestone_id,
                            &command,
                            &key,
                            now,
                        )
                        .await?;
                        Ok(ProjectCommandHttpResponse {
                            data: serde_json::to_value(receipt).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Create (no `project_id`) or edit one project brief and its complete
    /// membership. The retained purchase purpose is `new-work` for both
    /// operations with an `existing` source read on edit; an exact replay is
    /// admitted by retained history. Staff facts come from the People owner.
    pub async fn save_project<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        project_id: Option<String>,
        command: SaveProjectCommand,
        key: String,
    ) -> Result<ProjectSaveHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let project_id = project_id.clone();
                    let command = command.clone();
                    let key = key.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let now = clock.now();
                        let user_id = current.user_id().as_str().to_owned();
                        let staff = people_staff_facts::active_staff(
                            connection,
                            company.as_str(),
                            &user_id,
                        )
                        .await?;
                        let actor_branch = staff.as_ref().and_then(|fact| fact.branch_id.clone());
                        let actor_department =
                            staff.as_ref().and_then(|fact| fact.department_id.clone());
                        let mut active_staff_users = std::collections::BTreeSet::new();
                        if staff.is_some() {
                            active_staff_users.insert(user_id.clone());
                        }
                        for member in command.unique_member_user_ids() {
                            // An unusable member identifier is simply not an
                            // active staff link; the owner command rejects it.
                            if RecordId::new(member.clone()).is_err() {
                                continue;
                            }
                            if people_staff_facts::active_staff(
                                connection,
                                company.as_str(),
                                &member,
                            )
                            .await?
                            .is_some()
                            {
                                active_staff_users.insert(member);
                            }
                        }
                        let new_work = purchase_allowed(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            "projects.wbs",
                            CapabilityPurpose::NewWork,
                            now,
                        )
                        .await;
                        let settle_existing = purchase_allowed(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            "projects.wbs",
                            CapabilityPurpose::SettleExisting,
                            now,
                        )
                        .await;
                        let history = purchase_allowed(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            "projects.wbs",
                            CapabilityPurpose::History,
                            now,
                        )
                        .await;
                        let actor = SaveProjectActor {
                            command: ProjectCommandActor {
                                user_id,
                                company_id: company.clone(),
                                branch_id: current.selection().workspace().branch_id.clone(),
                                department_id: current
                                    .selection()
                                    .workspace()
                                    .department_id
                                    .clone(),
                                assignment_id: current
                                    .selection()
                                    .assignment()
                                    .id
                                    .as_str()
                                    .to_owned(),
                                permissions: current.command_iam_metadata().permissions.clone(),
                                modules: current.modules().to_vec(),
                                expires_at: current.expires_at(),
                                active_staff: staff.is_some(),
                                wbs_new_work: new_work,
                                wbs_settle_existing: settle_existing,
                            },
                            staff_branch_id: actor_branch,
                            staff_department_id: actor_department,
                            active_staff_users,
                            purchase: ProjectSavePurchase {
                                new_work,
                                settle_existing,
                                history,
                            },
                        };
                        let mut repository = PgProjectSaveCommands::new(connection);
                        let receipt = save_project(
                            &actor,
                            &mut repository,
                            project_id.as_deref(),
                            &command,
                            &key,
                            now,
                        )
                        .await?;
                        Ok(ProjectSaveHttpResponse {
                            data: serde_json::to_value(receipt).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn read_project_attachment<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access: ProjectAttachmentReadAccess,
        store: Option<Arc<LocalOriginalStore>>,
    ) -> Result<ProjectAttachmentReadOutcome, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let access = access.clone();
                    let store = store.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor =
                            project_attachment_read_actor(connection, current, &company).await?;
                        let response = match access {
                            ProjectAttachmentReadAccess::Sets { project_id } => {
                                let sets =
                                    project_attachment_sets(connection, &actor, &project_id, now)
                                        .await?;
                                ProjectAttachmentReadOutcome::Data(
                                    ProjectAttachmentReadHttpResponse {
                                        data: serde_json::to_value(sets)
                                            .map_err(|_| attachment_invalid())?,
                                        context: context(current),
                                    },
                                )
                            }
                            ProjectAttachmentReadAccess::Links { project_id, set_id } => {
                                let links = project_attachment_links(
                                    connection,
                                    &actor,
                                    &project_id,
                                    &set_id,
                                    now,
                                )
                                .await?;
                                ProjectAttachmentReadOutcome::Data(
                                    ProjectAttachmentReadHttpResponse {
                                        data: serde_json::to_value(links)
                                            .map_err(|_| attachment_invalid())?,
                                        context: context(current),
                                    },
                                )
                            }
                            ProjectAttachmentReadAccess::LinksBySet { set_id } => {
                                let links = project_attachment_links_by_set(
                                    connection, &actor, &set_id, now,
                                )
                                .await?;
                                ProjectAttachmentReadOutcome::Data(
                                    ProjectAttachmentReadHttpResponse {
                                        data: serde_json::to_value(links)
                                            .map_err(|_| attachment_invalid())?,
                                        context: context(current),
                                    },
                                )
                            }
                            ProjectAttachmentReadAccess::Status {
                                project_id,
                                link_id,
                            } => {
                                let status = project_attachment_link_status(
                                    connection,
                                    &actor,
                                    &project_id,
                                    &link_id,
                                    now,
                                )
                                .await?;
                                ProjectAttachmentReadOutcome::Data(
                                    ProjectAttachmentReadHttpResponse {
                                        data: serde_json::to_value(status)
                                            .map_err(|_| attachment_invalid())?,
                                        context: context(current),
                                    },
                                )
                            }
                            ProjectAttachmentReadAccess::StatusByLink { link_id } => {
                                let status = project_attachment_link_status_by_link(
                                    connection, &actor, &link_id, now,
                                )
                                .await?;
                                ProjectAttachmentReadOutcome::Data(
                                    ProjectAttachmentReadHttpResponse {
                                        data: serde_json::to_value(status)
                                            .map_err(|_| attachment_invalid())?,
                                        context: context(current),
                                    },
                                )
                            }
                            ProjectAttachmentReadAccess::ContentByLink { link_id, variant } => {
                                let project_id = project_attachment_link_target_id(
                                    connection, company.as_str(), &link_id,
                                )
                                .await?
                                .ok_or_else(|| BusinessError::new(
                                    FailureKind::NotFound,
                                    "ATTACHMENT_LINK_NOT_FOUND",
                                    "File link not found.",
                                ))?;
                                let store = ProjectContentStore(store.as_deref());
                                let content = project_attachment_content(
                                    connection, &store, &actor, &project_id, &link_id, variant, now,
                                )
                                .await?;
                                ProjectAttachmentReadOutcome::Content(
                                    ProjectAttachmentContentHttpResponse {
                                        media_type: content.media_type,
                                        filename: content.filename,
                                        inline: content.inline,
                                        body: content.body,
                                    },
                                )
                            }
                            ProjectAttachmentReadAccess::Content {
                                project_id,
                                link_id,
                                variant,
                            } => {
                                let store = store
                                    .as_deref()
                                    .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                                let content = project_attachment_content(
                                    connection,
                                    store,
                                    &actor,
                                    &project_id,
                                    &link_id,
                                    variant,
                                    now,
                                )
                                .await?;
                                ProjectAttachmentReadOutcome::Content(
                                    ProjectAttachmentContentHttpResponse {
                                        media_type: content.media_type,
                                        filename: content.filename,
                                        inline: content.inline,
                                        body: content.body,
                                    },
                                )
                            }
                        };
                        Ok(response)
                    })
                },
            )
            .await
    }

    pub async fn bind_project_attachment<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        set_id: String,
        expected_version: i64,
        key: String,
    ) -> Result<ProjectAttachmentHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let set_id = set_id.clone();
                    let key = key.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    Box::pin(async move {
                        Self::bind_project_attachment_in_unit(
                            connection,
                            current,
                            clock.as_ref(),
                            BindProjectAttachmentInput {
                                holding: &holding,
                                company: &company,
                                catalogue: &catalogue,
                                set_id: &set_id,
                                expected_version,
                                key: &key,
                            },
                        )
                        .await
                    })
                },
            )
            .await
    }

    /// Bind and record the result on the caller's selected Holding write transaction.
    /// The caller enforces route availability and Projects command access
    /// (records.write, the projects module, and the projects destination).
    /// The caller must roll back the unit on an error, including receipt write failure.
    pub(crate) async fn bind_project_attachment_in_unit(
        connection: &mut PgConnection,
        current: &AuthorizedWorkContext,
        clock: &C,
        input: BindProjectAttachmentInput<'_>,
    ) -> Result<ProjectAttachmentHttpResponse, Error> {
        let BindProjectAttachmentInput {
            holding,
            company,
            catalogue,
            set_id,
            expected_version,
            key,
        } = input;
        if current.holding_id() != holding || &current.selection().workspace().company_id != company
        {
            return Err(scope().into());
        }
        current.require_permission("records.write")?;
        let key = CommandKey::new(key.to_owned())?;
        let now = clock.now();
        let actor =
            Self::attachment_actor_at(connection, current, holding, company, catalogue, now).await?;
        let facts = project_attachment_set_facts(connection, company.as_str(), set_id)
            .await?
            .ok_or_else(attachment_set_not_found)?;
        if facts.company_id != company.as_str() {
            return Err(attachment_set_not_found().into());
        }
        if facts.target_type != "project" {
            return Err(BusinessError::invalid(
                "ATTACHMENT_TARGET_UNSUPPORTED",
                "This attachment target has no native Projects policy.",
            )
            .into());
        }
        if facts.component_kind != "record" {
            return Err(BusinessError::invalid(
                "ACTION_EVIDENCE_DOMAIN_BIND_REQUIRED",
                "Action, line and event evidence must bind inside its domain command.",
            )
            .into());
        }
        if !PROJECT_ATTACHMENT_PURPOSES.contains(&facts.purpose_key.as_str()) {
            return Err(attachment_invalid().into());
        }
        // The Projects receipt is the replay authority. Check it
        // before reading the now-bound draft links or stepping the
        // project version a second time.
        let stored = {
            let mut receipts = PgProjectAttachmentCommandReceipts::new(connection);
            receipts.stored_receipt(key.as_str()).await?
        };
        if let Some(receipt) =
            replay_project_attachment_binding(stored, &actor, set_id, expected_version)?
        {
            let manifest =
                project_attachment_bound_manifest(connection, company.as_str(), set_id, &facts.target_id)
                    .await?;
            let data = attachment_response_data(&receipt, &manifest)?;
            return Ok(ProjectAttachmentHttpResponse {
                data,
                context: context(current),
            });
        }
        if facts.expected_target_version != expected_version {
            return Err(attachment_set_changed().into());
        }
        if facts.state != "draft" {
            return Err(attachment_set_locked().into());
        }
        let link_ids = project_attachment_link_ids(connection, company.as_str(), set_id).await?;
        if link_ids.is_empty() {
            return Err(attachment_set_empty().into());
        }
        let command = ProjectAttachmentBindingCommand {
            target_type: "project".into(),
            target_id: facts.target_id.clone(),
            expected_version: facts.expected_target_version,
            // Retained project-target writes authorize `new-work`
            // and the exact `projects.wbs` capability.
            purpose: "new-work".into(),
            link_ids,
            caption: None,
        };
        let binding =
            bind_project_attachment_with_current_facts(connection, &actor, &command, now).await?;
        let manifest =
            project_attachment_bound_manifest(connection, company.as_str(), set_id, &facts.target_id)
                .await?;
        let bound = manifest
            .iter()
            .map(|item| ProjectAttachmentBoundLink {
                link_id: item.link_id.clone(),
                source_id: item.source_id.clone(),
            })
            .collect::<Vec<_>>();
        let receipt = project_attachment_command_receipt(&binding, &bound)?;
        let plan = ProjectAttachmentReceiptPlan {
            key: key.as_str().to_owned(),
            operation: PROJECT_ATTACHMENT_BIND_OPERATION.to_owned(),
            company_id: company.as_str().to_owned(),
            actor_id: actor.user_id.clone(),
            request_fingerprint: project_attachment_fingerprint(&actor, set_id, expected_version)?,
            set_id: set_id.to_owned(),
            receipt: receipt.clone(),
            authority_json: project_attachment_authority_json(&actor)?,
            now: now.get(),
        };
        let mut receipts = PgProjectAttachmentCommandReceipts::new(connection);
        receipts.record_receipt(&plan).await?;
        let data = attachment_response_data(&receipt, &manifest)?;
        Ok(ProjectAttachmentHttpResponse {
            data,
            context: context(current),
        })
    }

    async fn attachment_actor_at(
        connection: &mut PgConnection,
        current: &AuthorizedWorkContext,
        holding: &HoldingId,
        company: &CompanyId,
        catalogue: &CommercialCatalogue,
        now: erpx_platform_shared_server::public::TimestampMillis,
    ) -> Result<ProjectAttachmentActor, BusinessError> {
        let active_staff = people_staff_facts::active_staff(
            connection,
            company.as_str(),
            current.user_id().as_str(),
        )
        .await?
        .is_some();
        let wbs_purchased = purchase_allowed(
            connection,
            holding,
            company,
            catalogue,
            "projects.wbs",
            CapabilityPurpose::NewWork,
            now,
        )
        .await;
        Ok(ProjectAttachmentActor {
            user_id: current.user_id().as_str().to_owned(),
            company_id: company.clone(),
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
            active_staff,
            wbs_purchased,
        })
    }

    pub async fn create_project_attachment_set<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        body: ProjectAttachmentSetBody,
        key: String,
        availability: ProjectAttachmentIntakeAvailability,
    ) -> Result<ProjectAttachmentIntakeHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsIntakeSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let body = body.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let now = clock.now();
                        let actor = Self::attachment_actor_at(
                            connection, current, &holding, &company, &catalogue, now,
                        )
                        .await?;
                        let request = ProjectAttachmentSetRequest {
                            target_type: body.target_type,
                            target_id: body.target_id,
                            component_kind: body.component_kind,
                            component_ref: body.component_ref,
                            purpose_key: body.purpose_key,
                            expected_target_version: body.expected_target_version,
                        };
                        let set = create_project_attachment_set(
                            connection,
                            &actor,
                            &request,
                            &key,
                            availability,
                            now.get(),
                        )
                        .await
                        .map_err(business)?;
                        Ok(ProjectAttachmentIntakeHttpResponse {
                            data: serde_json::to_value(set).map_err(|_| attachment_invalid())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn reserve_project_attachment_file<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request: ReserveProjectAttachmentFileRequest,
    ) -> Result<ProjectAttachmentIntakeHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let ReserveProjectAttachmentFileRequest {
            set_id,
            body,
            key,
            holding_slug,
            availability,
        } = request;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsIntakeSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let body = body.clone();
                    let key = key.clone();
                    let set_id = set_id.clone();
                    let holding_slug = holding_slug.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let now = clock.now();
                        let actor = Self::attachment_actor_at(
                            connection, current, &holding, &company, &catalogue, now,
                        )
                        .await?;
                        let storage_limit =
                            erpx_manage_erpx_server::public::company_storage_limit(
                                connection, &company,
                            )
                            .await?;
                        let request = ProjectAttachmentFileRequest {
                            filename: body.filename,
                            media_type: body.media_type,
                            bytes: body.bytes,
                            caption: body.caption,
                            supersedes_link_id: body.supersedes_link_id,
                        };
                        let reservation = reserve_project_attachment_file(
                            connection,
                            &actor,
                            &request,
                            ReserveProject {
                                holding_id: holding.as_str(),
                                set_id: &set_id,
                                key: &key,
                                availability,
                                storage_limit,
                                now: now.get(),
                            },
                        )
                        .await
                        .map_err(business)?;
                        let upload_url = format!(
                            "/api/v1/holdings/{holding_slug}/project-attachments/uploads/{}/content",
                            reservation.upload_intent_id
                        );
                        Ok(ProjectAttachmentIntakeHttpResponse {
                            data: serde_json::json!({
                                "uploadIntentId": reservation.upload_intent_id,
                                "attachmentLinkId": reservation.attachment_link_id,
                                "uploadUrl": upload_url,
                                "expiresAt": reservation.expires_at,
                            }),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn complete_project_attachment_upload<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request: CompleteProjectAttachmentUploadRequest,
    ) -> Result<ProjectAttachmentIntakeHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let CompleteProjectAttachmentUploadRequest {
            upload_id,
            content_type,
            bytes,
            writer,
            availability,
        } = request;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsIntakeSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let upload_id = upload_id.clone();
                    let content_type = content_type.clone();
                    let bytes = bytes.clone();
                    let writer = writer.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let now = clock.now();
                        let actor = Self::attachment_actor_at(
                            connection, current, &holding, &company, &catalogue, now,
                        )
                        .await?;
                        let completion = complete_project_attachment_upload(
                            connection,
                            writer.as_ref(),
                            &actor,
                            CompleteProject {
                                upload_id: &upload_id,
                                content_type: &content_type,
                                bytes,
                                availability,
                                now: now.get(),
                            },
                        )
                        .await
                        .map_err(business)?;
                        Ok(ProjectAttachmentIntakeHttpResponse {
                            data: serde_json::to_value(completion)
                                .map_err(|_| attachment_invalid())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn project_attachment_upload_status<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        upload_id: String,
    ) -> Result<ProjectAttachmentIntakeHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                ProjectsIntakeSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let upload_id = upload_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = Self::attachment_actor_at(
                            connection, current, &holding, &company, &catalogue, now,
                        )
                        .await?;
                        let status = project_attachment_upload_status(
                            connection,
                            &actor,
                            &upload_id,
                            now.get(),
                        )
                        .await
                        .map_err(business)?;
                        Ok(ProjectAttachmentIntakeHttpResponse {
                            data: serde_json::to_value(status).map_err(|_| attachment_invalid())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

#[derive(Clone, Copy)]
struct ProjectsIntakeSources;

impl HoldingWorkSourcePreparation for ProjectsIntakeSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            // Files intake serializes on its own advisory/row locks; only the
            // Company storage policy is a shared owner source read here.
            erpx_manage_erpx_server::public::lock_beta_policy_sources(connection).await?;
            Ok(())
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectsService<C> {
    fn command_input<Input>(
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

    pub async fn structure_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        project_id: String,
        command: ProjectStructureCommand,
        key: String,
    ) -> Result<ProjectStructureHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::command_access(),
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let project_id = project_id.clone();
                    let command = command.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let now = clock.now();
                        let staff =
                            staff_window(connection, current.user_id().as_str(), &company).await?;
                        let wbs_new_work = purchase_allowed(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            "projects.wbs",
                            CapabilityPurpose::NewWork,
                            now,
                        )
                        .await;
                        let wbs_settle_existing = purchase_allowed(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            "projects.wbs",
                            CapabilityPurpose::SettleExisting,
                            now,
                        )
                        .await;
                        let cost_history = purchase_allowed(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            "projects.costs",
                            CapabilityPurpose::History,
                            now,
                        )
                        .await;
                        let actor = structure_actor(
                            current,
                            company,
                            staff.0,
                            wbs_new_work,
                            wbs_settle_existing,
                            cost_history,
                        );
                        let mut repository = PgProjectStructureCommands::new(connection);
                        let receipt = execute_structure_command(
                            &actor,
                            &mut repository,
                            &project_id,
                            &command,
                            &key,
                            now,
                        )
                        .await?;
                        Ok(ProjectStructureHttpResponse {
                            data: serde_json::to_value(receipt).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    async fn actuals_actor_at(
        connection: &mut PgConnection,
        current: &AuthorizedWorkContext,
        holding: &HoldingId,
        company: &CompanyId,
        catalogue: &CommercialCatalogue,
        now: erpx_platform_shared_server::public::TimestampMillis,
    ) -> Result<ProjectActualsActor, BusinessError> {
        let staff = staff_window(connection, current.user_id().as_str(), company).await?;
        let time_new = purchase_allowed(
            connection,
            holding,
            company,
            catalogue,
            "projects.time",
            CapabilityPurpose::NewWork,
            now,
        )
        .await;
        let time_settle = purchase_allowed(
            connection,
            holding,
            company,
            catalogue,
            "projects.time",
            CapabilityPurpose::SettleExisting,
            now,
        )
        .await;
        let costs_new = purchase_allowed(
            connection,
            holding,
            company,
            catalogue,
            "projects.costs",
            CapabilityPurpose::NewWork,
            now,
        )
        .await;
        let costs_settle = purchase_allowed(
            connection,
            holding,
            company,
            catalogue,
            "projects.costs",
            CapabilityPurpose::SettleExisting,
            now,
        )
        .await;
        let cost_history = purchase_allowed(
            connection,
            holding,
            company,
            catalogue,
            "projects.costs",
            CapabilityPurpose::History,
            now,
        )
        .await;
        Ok(actuals_actor(
            current,
            company.clone(),
            staff,
            (time_new, time_settle, costs_new, costs_settle, cost_history),
        ))
    }

    pub async fn save_work_log<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        project_id: String,
        command: SaveWorkLogCommand,
        key: String,
    ) -> Result<ProjectActualsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let catalogue = self.catalogue.clone();
        self.actuals_operation(
            host,
            proof,
            self.command_input(input),
            "records.write",
            move |connection, current, holding, company, now| {
                let project_id = project_id.clone();
                let command = command.clone();
                let key = key.clone();
                let catalogue = catalogue.clone();
                Box::pin(async move {
                    let actor = Self::actuals_actor_at(
                        connection, current, holding, company, &catalogue, now,
                    )
                    .await?;
                    let mut repository = PgProjectActualsCommands::new(connection);
                    let receipt =
                        save_work_log(&actor, &mut repository, &project_id, &command, &key, now)
                            .await?;
                    Ok(receipt)
                })
            },
        )
        .await
    }

    pub async fn decide_work_log<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request: DecideWorkLogRequest,
    ) -> Result<ProjectActualsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let DecideWorkLogRequest {
            project_id,
            log_id,
            command,
            key,
        } = request;
        let catalogue = self.catalogue.clone();
        self.actuals_operation(
            host,
            proof,
            self.command_input(input),
            "records.write",
            move |connection, current, holding, company, now| {
                let project_id = project_id.clone();
                let log_id = log_id.clone();
                let command = command.clone();
                let key = key.clone();
                let catalogue = catalogue.clone();
                Box::pin(async move {
                    let actor = Self::actuals_actor_at(
                        connection, current, holding, company, &catalogue, now,
                    )
                    .await?;
                    let mut repository = PgProjectActualsCommands::new(connection);
                    let receipt = decide_work_log(
                        &actor,
                        &mut repository,
                        &project_id,
                        &log_id,
                        &command,
                        &key,
                        now,
                    )
                    .await?;
                    Ok(receipt)
                })
            },
        )
        .await
    }

    pub async fn create_cost<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: CreateCostAllocationCommand,
        key: String,
    ) -> Result<ProjectActualsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let catalogue = self.catalogue.clone();
        self.actuals_operation(
            host,
            proof,
            self.command_input(input),
            "finance.write",
            move |connection, current, holding, company, now| {
                let command = command.clone();
                let key = key.clone();
                let catalogue = catalogue.clone();
                Box::pin(async move {
                    let actor = Self::actuals_actor_at(
                        connection, current, holding, company, &catalogue, now,
                    )
                    .await?;
                    let mut repository = PgProjectActualsCommands::new(connection);
                    let receipt =
                        create_cost_allocation(&actor, &mut repository, &command, &key, now)
                            .await?;
                    Ok(receipt)
                })
            },
        )
        .await
    }

    pub async fn decide_cost<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        allocation_id: String,
        command: DecideCostAllocationCommand,
        key: String,
    ) -> Result<ProjectActualsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let catalogue = self.catalogue.clone();
        self.actuals_operation(
            host,
            proof,
            self.command_input(input),
            "finance.approve",
            move |connection, current, holding, company, now| {
                let allocation_id = allocation_id.clone();
                let command = command.clone();
                let key = key.clone();
                let catalogue = catalogue.clone();
                Box::pin(async move {
                    let actor = Self::actuals_actor_at(
                        connection, current, holding, company, &catalogue, now,
                    )
                    .await?;
                    let mut repository = PgProjectActualsCommands::new(connection);
                    let receipt = decide_cost_allocation(
                        &actor,
                        &mut repository,
                        &allocation_id,
                        &command,
                        &key,
                        now,
                    )
                    .await?;
                    Ok(receipt)
                })
            },
        )
        .await
    }

    async fn list_selected_actual_rows(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        project_id: &str,
        costs: bool,
    ) -> Result<ProjectActualsHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let catalogue = self.catalogue.clone();
        let project_id = project_id.to_owned();
        self.authorizer.execute_with_sources_deferred(
            host, proof, move || Ok(selection),
            WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::SelectedAssignment,
                module: None,
                destination: "projects".into(),
                api: true,
            },
            SelectedActualsReadSources,
            move |c, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let catalogue = catalogue.clone();
                let project_id = project_id.clone();
                Box::pin(async move {
                    let workspace = current.selection().workspace();
                    if current.holding_id() != &holding || workspace.company_id != company {
                        return Err(scope().into());
                    }
                    let mode = project_actuals_purchase_mode()?;
                    let read_scope = ActualsScope {
                        company: company.as_str().to_owned(),
                        user: current.user_id().as_str().to_owned(),
                        project: project_id,
                    };
                    let enforce_sources = mode != PackageEnforcementMode::Disabled;
                    let target_capability = if costs { "projects.costs" } else { "projects.time" };
                    let mut purchase = None;
                    let mut project = None;
                    if enforce_sources {
                        current.require_permission("records.read").map_err(|_| BusinessError::new(
                            FailureKind::Forbidden, "PROJECT_ACCESS_CHANGED", "Choose a current Project assignment.",
                        ))?;
                        let inspection = PgCompanyPurchaseReader::new(
                            holding.clone(), company.clone(), c, &catalogue,
                        ).inspect(&PurchaseRequest {
                            capabilities: vec![target_capability.into(), "projects.wbs".into()],
                            purpose: CapabilityPurpose::History,
                            mode,
                        }, clock.now()).await?;
                        require_actuals_history(&inspection.access, target_capability)?;
                        project = Some(read_selected_visible_project(c, &read_scope).await?.ok_or_else(|| {
                            missing_actuals_project("Project not found in the current workspace.")
                        })?);
                        purchase = Some(inspection);
                    }
                    if costs && current.require_permission("finance.read").is_err() {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden, "FINANCE_PERMISSION_REQUIRED",
                            "The finance.read permission is required for project cost actuals.",
                        ).into());
                    }
                    if let Some(inspection) = purchase {
                        require_actuals_history(&inspection.access, "projects.wbs")?;
                    }
                    let project = match project {
                        Some(project) => project,
                        None => read_selected_visible_project(c, &read_scope).await?.ok_or_else(|| {
                            missing_actuals_project("Project not found.")
                        })?,
                    };
                    if costs && (
                        workspace.branch_id.as_ref().is_some_and(|id| project.branch_id.as_deref() != Some(id.as_str()))
                        || workspace.department_id.as_ref().is_some_and(|id| project.department_id.as_deref() != Some(id.as_str()))
                    ) {
                        return Err(missing_actuals_project("Project not found in the current finance scope.").into());
                    }
                    let data = if costs {
                        serde_json::to_value(read_selected_cost_allocations(c, &read_scope).await?)
                    } else {
                        serde_json::to_value(read_selected_work_logs(c, &read_scope).await?)
                    }.map_err(|_| unavailable())?;
                    erpx_identity_access_server::public::selected_command_authority::require_selected_actor_current(
                        c, current, clock.now().get(),
                    ).await?;
                    Ok(ProjectActualsHttpResponse { data, context: context(current) })
                })
            },
        ).await
    }

    pub async fn list_cost_sources<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        project_id: String,
    ) -> Result<ProjectActualsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.list_cost_sources_selected(host, proof, input, Ok(project_id), false)
            .await
    }

    async fn list_cost_sources_selected<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        project_id: Result<String, BusinessError>,
        finance_alias: bool,
    ) -> Result<ProjectActualsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let catalogue = self.catalogue.clone();
        self.actuals_operation(
            host,
            proof,
            input,
            "finance.read",
            move |connection, current, holding, company, now| {
                let project_id = project_id.clone();
                let catalogue = catalogue.clone();
                Box::pin(async move {
                    let project_id = project_id?;
                    current.require_permission("records.read")?;
                    if !purchase_allowed(
                        connection,
                        holding,
                        company,
                        &catalogue,
                        "projects.wbs",
                        CapabilityPurpose::History,
                        now,
                    )
                    .await
                    {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "PACKAGE_REQUIRED",
                            "This Project work requires its purchased capability or retained history.",
                        )
                        .into());
                    }
                    let actor = Self::actuals_actor_at(
                        connection, current, holding, company, &catalogue, now,
                    )
                    .await?;
                    let mut repository = PgProjectActualsCommands::new(connection);
                    let mut rows =
                        list_cost_sources(&actor, &mut repository, &project_id, now).await?;
                    let wire_amount = |minor: &str| {
                        let units = minor.parse::<i64>().map_err(|_| unavailable())?;
                        Ok::<String, BusinessError>(
                            DecimalAmount::from_units(i128::from(units), 2)?.decimal_string(),
                        )
                    };
                    for row in &mut rows {
                        if finance_alias {
                            validate_finance_cost_source(row)?;
                        }
                        row.debit = wire_amount(&row.debit_minor)?;
                        row.remaining = wire_amount(&row.remaining_minor)?;
                    }
                    Ok(rows)
                })
            },
        )
        .await
    }

    async fn actuals_operation<Input, Action, Output>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        permission: &'static str,
        action: Action,
    ) -> Result<ProjectActualsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Output: serde::Serialize + Send + 'static,
        Action: for<'a> Fn(
                &'a mut PgConnection,
                &'a AuthorizedWorkContext,
                &'a HoldingId,
                &'a CompanyId,
                erpx_platform_shared_server::public::TimestampMillis,
            ) -> PgWorkFuture<'a, Output, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: None,
                    destination: "projects".into(),
                    api: true,
                },
                ProjectsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let now = clock.now();
                    let action = action.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission(permission)?;
                        let receipt = action(connection, current, &holding, &company, now).await?;
                        Ok(ProjectActualsHttpResponse {
                            data: serde_json::to_value(receipt).map_err(|_| unavailable())?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

async fn staff_window(
    connection: &mut PgConnection,
    user_id: &str,
    company: &CompanyId,
) -> Result<(bool, String, Option<String>), BusinessError> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT e.start_date,e.end_date FROM hr_people p JOIN hr_engagements e          ON e.person_id=p.id AND e.company_id=p.company_id          WHERE p.user_id=$1 AND p.company_id=$2 AND p.status='active'          AND p.merged_into_id IS NULL AND e.status='active'          ORDER BY e.start_date DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(company.as_str())
    .fetch_optional(connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(match row {
        Some((start, end)) => (true, start, end),
        None => (false, String::new(), None),
    })
}

async fn purchase_allowed(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    capability: &str,
    purpose: CapabilityPurpose,
    now: erpx_platform_shared_server::public::TimestampMillis,
) -> bool {
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, catalogue);
    let request = PurchaseRequest {
        capabilities: vec![capability.to_owned()],
        purpose,
        mode: PackageEnforcementMode::Enforced,
    };
    match reader.inspect(&request, now).await {
        Ok(inspection) => inspection.require_allowed().is_ok(),
        Err(_) => false,
    }
}

/// One response image for both the fresh bind and an exact replay. The retained
/// document client consumes `setId`/`version`/`manifest`; the Projects receipt
/// fields stay present so callers can verify the owner-owned command result.
fn attachment_response_data(
    receipt: &ProjectAttachmentCommandReceipt,
    manifest: &[erpx_files_server::public::project_attachment::ProjectAttachmentManifestItem],
) -> Result<Value, BusinessError> {
    let mut value = serde_json::to_value(receipt).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "PROJECTS_UNAVAILABLE",
            "The Projects workspace is unavailable.",
        )
    })?;
    let Value::Object(ref mut object) = value else {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PROJECTS_UNAVAILABLE",
            "The Projects workspace is unavailable.",
        ));
    };
    object.insert(
        "setId".into(),
        Value::String(receipt.attachment_set_id.clone()),
    );
    object.insert(
        "manifest".into(),
        serde_json::to_value(manifest).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "PROJECTS_UNAVAILABLE",
                "The Projects workspace is unavailable.",
            )
        })?,
    );
    Ok(value)
}

fn structure_actor(
    current: &AuthorizedWorkContext,
    company: CompanyId,
    active_staff: bool,
    wbs_new_work: bool,
    wbs_settle_existing: bool,
    cost_history: bool,
) -> ProjectStructureActor {
    ProjectStructureActor {
        command: ProjectCommandActor {
            user_id: current.user_id().as_str().to_owned(),
            company_id: company,
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            assignment_id: current.selection().assignment().id.as_str().to_owned(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
            active_staff,
            wbs_new_work,
            wbs_settle_existing,
        },
        cost_history,
    }
}

fn actuals_actor(
    current: &AuthorizedWorkContext,
    company: CompanyId,
    staff: (bool, String, Option<String>),
    flags: (bool, bool, bool, bool, bool),
) -> ProjectActualsActor {
    ProjectActualsActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: company,
        branch_id: current.selection().workspace().branch_id.clone(),
        department_id: current.selection().workspace().department_id.clone(),
        assignment_id: current.selection().assignment().id.as_str().to_owned(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
        active_staff: staff.0,
        staff_start_date: staff.1,
        staff_end_date: staff.2,
        time_new_work: flags.0,
        time_settle_existing: flags.1,
        costs_new_work: flags.2,
        costs_settle_existing: flags.3,
        cost_history: flags.4,
    }
}

pub struct ProjectsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<ProjectsService<C>>,
}

impl<C: Clock + Send + Sync + 'static> ProjectsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<ProjectsService<C>>,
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
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    fn selected_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let (proof, mut selection) = self.context(headers)?;
        if unique_request_header(headers, "x-erpx-context-company")?
            != Some(selection.company_id.as_str())
        {
            return Err(scope());
        }
        selection.expected = Some(ExpectedWorkSelection {
            revision: unique_request_header(headers, "x-erpx-context-revision")?
                .ok_or_else(scope)?
                .parse()
                .map_err(|_| scope())?,
            assignment_id: AssignmentId::new(
                unique_request_header(headers, "x-erpx-context-assignment")?
                    .ok_or_else(scope)?,
            )?,
            assignment_version: unique_request_header(
                headers,
                "x-erpx-context-assignment-version",
            )?
            .ok_or_else(scope)?
            .parse()
            .map_err(|_| scope())?,
        });
        Ok((proof, selection))
    }
}

pub struct ProjectAttachmentReadBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<ProjectsService<C>>,
    store: Option<Arc<LocalOriginalStore>>,
}

impl<C: Clock + Send + Sync + 'static> ProjectAttachmentReadBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<ProjectsService<C>>,
        store: Option<Arc<LocalOriginalStore>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            store,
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
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectAttachmentReadHttpBackend
    for ProjectAttachmentReadBackend<C>
{
    fn sets<'a>(
        &'a self,
        request: ProjectAttachmentReadSetsHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match self
                .service
                .read_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ProjectAttachmentReadAccess::Sets {
                        project_id: request.project_id.to_owned(),
                    },
                    self.store.clone(),
                )
                .await
                .map_err(business)?
            {
                ProjectAttachmentReadOutcome::Data(response) => Ok(response),
                ProjectAttachmentReadOutcome::Content(_) => Err(attachment_invalid()),
            }
        })
    }

    fn links<'a>(
        &'a self,
        request: ProjectAttachmentReadLinksHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match self
                .service
                .read_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ProjectAttachmentReadAccess::Links {
                        project_id: request.project_id.to_owned(),
                        set_id: request.set_id.to_owned(),
                    },
                    self.store.clone(),
                )
                .await
                .map_err(business)?
            {
                ProjectAttachmentReadOutcome::Data(response) => Ok(response),
                ProjectAttachmentReadOutcome::Content(_) => Err(attachment_invalid()),
            }
        })
    }

    fn status<'a>(
        &'a self,
        request: ProjectAttachmentReadStatusHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match self
                .service
                .read_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ProjectAttachmentReadAccess::Status {
                        project_id: request.project_id.to_owned(),
                        link_id: request.link_id.to_owned(),
                    },
                    self.store.clone(),
                )
                .await
                .map_err(business)?
            {
                ProjectAttachmentReadOutcome::Data(response) => Ok(response),
                ProjectAttachmentReadOutcome::Content(_) => Err(attachment_invalid()),
            }
        })
    }

    fn content<'a>(
        &'a self,
        request: ProjectAttachmentReadContentHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentContentHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let variant = ProjectAttachmentContentVariant::parse(request.variant)?;
            match self
                .service
                .read_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ProjectAttachmentReadAccess::Content {
                        project_id: request.project_id.to_owned(),
                        link_id: request.link_id.to_owned(),
                        variant,
                    },
                    self.store.clone(),
                )
                .await
                .map_err(business)?
            {
                ProjectAttachmentReadOutcome::Content(response) => Ok(response),
                ProjectAttachmentReadOutcome::Data(_) => Err(attachment_invalid()),
            }
        })
    }

    fn links_by_set<'a>(
        &'a self,
        request: ProjectAttachmentReadLinksBySetHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match self
                .service
                .read_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ProjectAttachmentReadAccess::LinksBySet {
                        set_id: request.set_id.to_owned(),
                    },
                    self.store.clone(),
                )
                .await
                .map_err(business)?
            {
                ProjectAttachmentReadOutcome::Data(response) => Ok(response),
                ProjectAttachmentReadOutcome::Content(_) => Err(attachment_invalid()),
            }
        })
    }

    fn status_by_link<'a>(
        &'a self,
        request: ProjectAttachmentReadStatusByLinkHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match self
                .service
                .read_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ProjectAttachmentReadAccess::StatusByLink {
                        link_id: request.link_id.to_owned(),
                    },
                    self.store.clone(),
                )
                .await
                .map_err(business)?
            {
                ProjectAttachmentReadOutcome::Data(response) => Ok(response),
                ProjectAttachmentReadOutcome::Content(_) => Err(attachment_invalid()),
            }
        })
    }

    fn content_by_link<'a>(
        &'a self,
        request: ProjectAttachmentReadContentByLinkHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentContentHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let variant = ProjectAttachmentContentVariant::parse(request.variant)?;
            match self
                .service
                .read_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ProjectAttachmentReadAccess::ContentByLink {
                        link_id: request.link_id.to_owned(),
                        variant,
                    },
                    self.store.clone(),
                )
                .await
                .map_err(business)?
            {
                ProjectAttachmentReadOutcome::Content(response) => Ok(response),
                ProjectAttachmentReadOutcome::Data(_) => Err(attachment_invalid()),
            }
        })
    }
}

pub struct ProjectAttachmentIntakeBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<ProjectsService<C>>,
    writer: Option<Arc<LocalFieldQuarantineWriter>>,
    availability: ProjectAttachmentIntakeAvailability,
}

impl<C: Clock + Send + Sync + 'static> ProjectAttachmentIntakeBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<ProjectsService<C>>,
        writer: Option<Arc<LocalFieldQuarantineWriter>>,
        availability: ProjectAttachmentIntakeAvailability,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            writer,
            availability,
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
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    fn selected_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let (proof, mut selection) = self.context(headers)?;
        if unique_request_header(headers, "x-erpx-context-company")?
            != Some(selection.company_id.as_str())
        {
            return Err(scope());
        }
        selection.expected = Some(ExpectedWorkSelection {
            revision: unique_request_header(headers, "x-erpx-context-revision")?
                .ok_or_else(scope)?
                .parse()
                .map_err(|_| scope())?,
            assignment_id: AssignmentId::new(
                unique_request_header(headers, "x-erpx-context-assignment")?
                    .ok_or_else(scope)?,
            )?,
            assignment_version: unique_request_header(
                headers,
                "x-erpx-context-assignment-version",
            )?
            .ok_or_else(scope)?
            .parse()
            .map_err(|_| scope())?,
        });
        Ok((proof, selection))
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectAttachmentIntakeHttpBackend
    for ProjectAttachmentIntakeBackend<C>
{
    fn create<'a>(
        &'a self,
        request: ProjectAttachmentSetCreateHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .create_project_attachment_set(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.input.clone(),
                    request.key.to_owned(),
                    self.availability,
                )
                .await
                .map_err(business)
        })
    }

    fn reserve<'a>(
        &'a self,
        request: ProjectAttachmentReserveHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .reserve_project_attachment_file(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ReserveProjectAttachmentFileRequest {
                        set_id: request.set_id.to_owned(),
                        body: request.input.clone(),
                        key: request.key.to_owned(),
                        holding_slug: request.holding_slug.to_owned(),
                        availability: self.availability,
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn complete<'a>(
        &'a self,
        request: ProjectAttachmentCompleteHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
        Box::pin(async move {
            let writer = self.writer.clone().ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "FILES_PROJECT_ATTACHMENT_UNAVAILABLE",
                    "The Project file source is temporarily unavailable.",
                )
            })?;
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .complete_project_attachment_upload(
                    request.host,
                    proof,
                    move || Ok(selection),
                    CompleteProjectAttachmentUploadRequest {
                        upload_id: request.upload_id.to_owned(),
                        content_type: request.content_type.to_owned(),
                        bytes: request.bytes.to_vec(),
                        writer,
                        availability: self.availability,
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn status<'a>(
        &'a self,
        request: ProjectAttachmentUploadStatusHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .project_attachment_upload_status(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.upload_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectWbsHttpBackend for ProjectsBackend<C> {
    fn read<'a>(
        &'a self,
        request: ProjectWbsHttpRequest<'a>,
    ) -> ProjectWbsHttpFuture<'a, ProjectWbsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .wbs(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.project_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectGraphHttpBackend for ProjectsBackend<C> {
    fn read<'a>(
        &'a self,
        request: ProjectGraphHttpRequest<'a>,
    ) -> ProjectGraphHttpFuture<'a, ProjectGraphHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .graph(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.project_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectStructureHttpBackend for ProjectsBackend<C> {
    fn execute<'a>(
        &'a self,
        request: ProjectStructureHttpRequest<'a>,
    ) -> ProjectStructureHttpFuture<'a, ProjectStructureHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .structure_command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.project_id.to_owned(),
                    request.input.clone(),
                    request.key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectActualsHttpBackend for ProjectsBackend<C> {
    fn list_actual_rows<'a>(
        &'a self,
        host: &'a str,
        project_id: &'a str,
        headers: &'a HeaderMap,
        costs: bool,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(headers)?;
            self.service.list_selected_actual_rows(host, proof, selection, project_id, costs)
                .await.map_err(business)
        })
    }

    fn list_cost_sources<'a>(
        &'a self,
        host: &'a str,
        project_id: &'a str,
        headers: &'a HeaderMap,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(headers)?;
            self.service
                .list_cost_sources(host, proof, move || Ok(selection), project_id.to_owned())
                .await
                .map_err(business)
        })
    }

    fn list_finance_cost_sources<'a>(
        &'a self,
        host: &'a str,
        origin: &'a str,
        query: Option<&'a str>,
        headers: &'a HeaderMap,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(headers)?;
            let captured = CapturedHoldingMutation::capture(headers, branch, department);
            let company = self.service.company().clone();
            let project_id = finance_cost_sources_project_id(
                query,
                unique_request_header(headers, "origin"),
                origin,
            );
            self.service
                .list_cost_sources_selected(
                    host,
                    inbound.into_proof(),
                    move || captured.resolve_read(company),
                    project_id,
                    true,
                )
                .await
                .map_err(|error| {
                    let failure = business(error);
                    match (failure.kind, failure.code) {
                        (
                            FailureKind::Unavailable,
                            "PROJECT_ACTUALS_LANE27_REQUEST_INVALID"
                            | "PROJECT_ACTUALS_LANE27_RESPONSE_INVALID"
                            | "WORK_CONTEXT_CHANGED",
                        ) => failure,
                        (FailureKind::Unavailable, _) => {
                            finance_cost_sources_unavailable("PROJECT_ACTUALS_LANE27_UNAVAILABLE")
                        }
                        _ => failure,
                    }
                })
        })
    }

    fn save_work_log<'a>(
        &'a self,
        request: ProjectWorkLogHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .save_work_log(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.project_id.to_owned(),
                    request.input.clone(),
                    request.key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    fn decide_work_log<'a>(
        &'a self,
        request: ProjectWorkLogDecisionHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .decide_work_log(
                    request.host,
                    proof,
                    move || Ok(selection),
                    DecideWorkLogRequest {
                        project_id: request.project_id.to_owned(),
                        log_id: request.log_id.to_owned(),
                        command: request.input.clone(),
                        key: request.key.to_owned(),
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn create_cost<'a>(
        &'a self,
        request: ProjectCostAllocationHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .create_cost(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.input.clone(),
                    request.key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    fn decide_cost<'a>(
        &'a self,
        request: ProjectCostAllocationDecisionHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .decide_cost(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.allocation_id.to_owned(),
                    request.input.clone(),
                    request.key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectMilestoneCommandHttpBackend for ProjectsBackend<C> {
    fn save<'a>(
        &'a self,
        request: ProjectMilestoneSaveHttpRequest<'a>,
    ) -> ProjectCommandHttpFuture<'a, ProjectCommandHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .save_milestone(
                    request.host,
                    proof,
                    move || Ok(selection),
                    SaveMilestoneRequest {
                        project_id: request.project_id.to_owned(),
                        milestone_id: request.milestone_id.map(str::to_owned),
                        command: request.input.clone(),
                        key: request.key.to_owned(),
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn transition<'a>(
        &'a self,
        request: ProjectMilestoneTransitionHttpRequest<'a>,
    ) -> ProjectCommandHttpFuture<'a, ProjectCommandHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .transition_milestone(
                    request.host,
                    proof,
                    move || Ok(selection),
                    TransitionMilestoneRequest {
                        project_id: request.project_id.to_owned(),
                        milestone_id: request.milestone_id.to_owned(),
                        command: request.input.clone(),
                        key: request.key.to_owned(),
                    },
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectSaveHttpBackend for ProjectsBackend<C> {
    fn save<'a>(
        &'a self,
        request: ProjectSaveHttpRequest<'a>,
    ) -> ProjectSaveHttpFuture<'a, ProjectSaveHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .save_project(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.project_id.map(str::to_owned),
                    request.input.clone(),
                    request.key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> ProjectAttachmentBindHttpBackend for ProjectsBackend<C> {
    fn bind<'a>(
        &'a self,
        request: ProjectAttachmentBindHttpRequest<'a>,
    ) -> ProjectAttachmentHttpFuture<'a, ProjectAttachmentHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.selected_context(request.headers)?;
            self.service
                .bind_project_attachment(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.set_id.to_owned(),
                    request.expected_version,
                    request.key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<ProjectWbsHttpTarget>) -> Result<axum::Router, BusinessError> {
    projects_router(targets)
}

#[allow(dead_code)]
fn _project_attachment_router(
    targets: Vec<ProjectAttachmentHttpTarget>,
) -> Result<axum::Router, BusinessError> {
    project_attachment_router(targets)
}

impl<C: Clock + Send + Sync + 'static>
    erpx_projects_server::public::project_handoffs_http::HandoffViewHttpBackend
    for ProjectsBackend<C>
{
    fn read<'a>(
        &'a self,
        _actor: &'a erpx_projects_server::public::project_handoffs::HandoffViewActor,
        request: erpx_projects_server::public::project_handoffs_http::HandoffViewHttpRequest<'a>,
    ) -> erpx_projects_server::public::project_handoffs_http::HandoffViewHttpFuture<
        'a,
        erpx_projects_server::public::project_handoffs_http::HandoffViewHttpResponse,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .handoffs(
                    request.host,
                    proof,
                    selection,
                    request.project_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::finance_cost_sources_project_id;

    fn code(q: Option<&str>, o: Option<&str>) -> Result<String, &'static str> {
        finance_cost_sources_project_id(q, Ok(o), "https://acme.example.test")
            .map_err(|e| e.code)
    }

    #[test]
    fn fin_src_id_exact_origin() {
        assert_eq!(
            code(Some("projectId=p1"), Some("https://acme.example.test")),
            Ok("p1".to_owned())
        );
        assert_eq!(
            code(Some("projectId=p1"), Some("https://acme.example.test/")),
            Ok("p1".to_owned())
        );
        assert_eq!(code(Some("projectId=p1"), None), Ok("p1".to_owned()));
    }

    #[test]
    fn fin_src_id_rejects_foreign_origin() {
        for o in [
            "http://acme.example.test",
            "https://acme.example.test:8443",
            "https://other.example.test",
            "https://user@acme.example.test",
            "https://acme.example.test/path",
            "https://acme.example.test/?x=1",
            "https://acme.example.test/#x",
        ] {
            assert_eq!(
                code(Some("projectId=p1"), Some(o)),
                Err("WORK_CONTEXT_CHANGED"),
                "{o}"
            );
        }
        assert_eq!(
            code(Some("projectId=p1"), Some("::bad")),
            Err("PROJECT_ACTUALS_LANE27_REQUEST_INVALID")
        );
    }

    #[test]
    fn fin_src_id_rejects_ambiguous_or_missing() {
        assert_eq!(
            code(Some("projectId=p1&projectId=p2"), None),
            Err("PROJECT_ACTUALS_LANE27_REQUEST_INVALID")
        );
        assert_eq!(code(None, None), Err("PROJECT_ID_REQUIRED"));
        assert_eq!(code(Some("projectId="), None), Err("PROJECT_ID_REQUIRED"));
        assert_eq!(
            code(Some("projectId=p%2F1"), None),
            Err("PROJECT_ACTUALS_LANE27_REQUEST_INVALID")
        );
    }
}
