//! Native Maintenance read assembly. Current Account/Holding authority remains
//! with the selected coordinator; owner ports supply the bounded workspace,
//! detail, preventive plans and cancellation facts.
use crate::business_http::BusinessScopeSlugs;
use crate::maintenance_create::{Create, MaintenanceCreationPreparation, execute_maintenance_create};
use crate::maintenance_parts::{MaintenancePartsSourcePreparation, execute_maintenance_issue_part};
use crate::maintenance_transitions::{
    MaintenanceTransitionsSourcePreparation, execute_maintenance_transition,
};
use erpx_commercial_server::public::{
    asset_package_mode::{ResolvedPackageEnvironment, resolve_assets_package_mode},
    capability_decision::purchased_accesses,
    purchases::{
        CapabilityPurpose, CompanyPurchaseReadPort, PackageEnforcementMode, PgCompanyPurchaseReader,
        current_package_catalogue, lock_commercial_authority_sources,
    },
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_maintenance_server::public::http::{
    MaintenanceHttpBackend, MaintenanceHttpCommandRequest, MaintenanceHttpDowntimeRequest,
    MaintenanceHttpFuture, MaintenanceHttpReadKind, MaintenanceHttpReadRequest,
    MaintenanceHttpResponse,
};
use erpx_maintenance_server::public::preventive_plan::{
    PreventivePlanAccess, PreventivePlanCommand, execute_preventive_plan_command,
};
use erpx_maintenance_server::public::read::{
    MaintenanceDowntimeQuery, read_maintenance_detail, read_maintenance_downtime_evidence,
    read_maintenance_plan_detail, read_maintenance_plans,
    read_maintenance_workspace_page,
};
use erpx_maintenance_server::public::{
    work_commands::{MaintenanceWorkCommand, NormalizedMaintenanceCreate},
    work_wire::MaintenanceChangeAction,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_platform_shared_server::public::{IdentifierSource, RecordId};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MAINTENANCE_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MAINTENANCE_UNAVAILABLE",
        "The Maintenance workspace is unavailable.",
    )
}

fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MAINTENANCE_COMMAND_UNAVAILABLE",
        "Native Maintenance commands are not enabled yet.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct MaintenanceSources;

impl HoldingWorkSourcePreparation for MaintenanceSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
struct MaintenancePresentationSources(bool);

impl HoldingWorkSourcePreparation for MaintenancePresentationSources {
    fn prepare<'c>(&'c self, connection: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if self.0 {
                lock_commercial_authority_sources(connection).await?;
            }
            Ok(())
        })
    }
}

#[derive(Clone)]
pub struct MaintenanceConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl MaintenanceConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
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

pub struct MaintenanceService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: MaintenanceConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> MaintenanceService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: MaintenanceConfiguration,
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

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: Some("maintenance".into()),
            destination: "maintenance".into(),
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

    async fn read_owned(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: MaintenanceHttpReadKind,
    ) -> Result<MaintenanceHttpResponse, Error> {
        let mode = maintenance_purchase_mode()?;
        let enforce_purchase = mode != PackageEnforcementMode::Disabled;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                MaintenancePresentationSources(enforce_purchase),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let kind = kind.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let list = matches!(kind, MaintenanceHttpReadKind::Plans);
                        let capability = match kind {
                            MaintenanceHttpReadKind::Plans | MaintenanceHttpReadKind::PlanDetail(_) =>
                                "assets.preventive",
                            _ => "assets.maintenance",
                        };
                        let purchases = if enforce_purchase {
                            read_maintenance_purchase_projection(connection, &holding, &company, capability, list, mode, now).await?
                        } else {
                            None
                        };
                        let mut data = match kind {
                            MaintenanceHttpReadKind::Workspace(cursor) => read_maintenance_workspace_page(connection, current, now, cursor.as_deref()).await?.value(),
                            MaintenanceHttpReadKind::Detail(id) => read_maintenance_detail(connection, current, &id, now).await?.value(),
                            MaintenanceHttpReadKind::Plans => Value::Array(read_maintenance_plans(connection, current, now).await?.into_iter().map(|plan| plan.value()).collect()),
                            MaintenanceHttpReadKind::PlanDetail(id) => read_maintenance_plan_detail(connection, current, &id, now).await?.value(),
                        };
                        if !list {
                            let people = erpx_maintenance_server::public::native_owner_options::read_owner_options_in_unit(connection, company.as_str()).await?;
                            let object = data.as_object_mut().ok_or_else(unavailable)?;
                            object.insert("people".into(), serde_json::to_value(people).map_err(|_| unavailable())?);
                            if let Some(purchases) = purchases {
                                object.insert("purchases".into(), purchases);
                            }
                        }
                        Ok(MaintenanceHttpResponse { data, context: context(current) })
                    })
                },
            )
            .await
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        cursor: Option<String>,
    ) -> Result<MaintenanceHttpResponse, Error>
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
                self.input(input),
                Self::access(),
                MaintenanceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let cursor = cursor.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let data = read_maintenance_workspace_page(connection, current, now, cursor.as_deref()).await?;
                        Ok(MaintenanceHttpResponse {
                            data: data.value(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<MaintenanceHttpResponse, Error>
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
                self.input(input),
                Self::access(),
                MaintenanceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let id = id.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let data = read_maintenance_detail(connection, current, &id, now).await?;
                        Ok(MaintenanceHttpResponse {
                            data: data.value(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn plans<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<MaintenanceHttpResponse, Error>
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
                self.input(input),
                Self::access(),
                MaintenanceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let plans = read_maintenance_plans(connection, current, now).await?;
                        let data =
                            Value::Array(plans.into_iter().map(|plan| plan.value()).collect());
                        Ok(MaintenanceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn downtime_evidence<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: MaintenanceDowntimeQuery,
    ) -> Result<MaintenanceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.downtime_evidence_inner(host, proof, input, query, false)
            .await
    }

    pub async fn downtime_evidence_owned<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: MaintenanceDowntimeQuery,
    ) -> Result<MaintenanceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.downtime_evidence_inner(host, proof, input, query, true)
            .await
    }

    async fn downtime_evidence_inner<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: MaintenanceDowntimeQuery,
        presented: bool,
    ) -> Result<MaintenanceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let mode = if presented {
            maintenance_purchase_mode()?
        } else {
            PackageEnforcementMode::Disabled
        };
        let enforce_purchase = presented && mode != PackageEnforcementMode::Disabled;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                MaintenancePresentationSources(enforce_purchase),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let query = query.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        if enforce_purchase {
                            read_maintenance_purchase_projection(
                                connection,
                                &holding,
                                &company,
                                "assets.downtime",
                                true,
                                mode,
                                now,
                            )
                            .await?;
                        }
                        let rows = read_maintenance_downtime_evidence(
                            connection,
                            current,
                            &query,
                            now,
                        )
                        .await?;
                        let data = Value::Array(rows.into_iter().map(|row| row.value()).collect());
                        Ok(MaintenanceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn plan_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<MaintenanceHttpResponse, Error>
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
                self.input(input),
                Self::access(),
                MaintenanceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let id = id.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let data =
                            read_maintenance_plan_detail(connection, current, &id, now).await?;
                        Ok(MaintenanceHttpResponse {
                            data: data.value(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Native work-order creation. Asset admission, active-work vacancy, owner
    /// eligibility, purchase, workflow receipt and notification share this unit.
    pub async fn create(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        key: erpx_platform_shared_server::public::CommandKey,
        input: NormalizedMaintenanceCreate,
    ) -> Result<MaintenanceHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        if selection.company_id != company {
            return Err(scope().into());
        }
        selection.mutation = true;
        let access = WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: Some("maintenance".into()),
            destination: "maintenance".into(),
            api: true,
        };
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                access,
                MaintenanceCreationPreparation,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let mut identifiers = MaintenanceIds;
                        let outcome = execute_maintenance_create(
                            connection,
                            Create {
                                current,
                                key: &key,
                                input: &input,
                                mode: PackageEnforcementMode::Enforced,
                                write_clock: clock.as_ref(),
                                guard_clock: clock.as_ref(),
                                identifiers: &mut identifiers,
                            },
                        )
                        .await?;
                        let data = serde_json::from_str(outcome.result.as_str()).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Conflict,
                                "MAINTENANCE_RESULT_INVALID",
                                "Refresh the asset before creating work.",
                            )
                        })?;
                        Ok(MaintenanceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Native transition/issue-part command. The preparation is selected from
    /// the owner command action before the first Holding snapshot; Account,
    /// current IAM, purchase history and the owner unit stay in one commit.
    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        command: MaintenanceWorkCommand,
    ) -> Result<MaintenanceHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        if selection.company_id != company {
            return Err(scope().into());
        }
        selection.mutation = true;
        let access = WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: Some("maintenance".into()),
            destination: "maintenance".into(),
            api: true,
        };
        let issue_part = matches!(
            command.input().action,
            MaintenanceChangeAction::IssuePart { .. }
        );
        if issue_part {
            self.authorizer
                .execute_with_sources(
                    host,
                    proof,
                    selection,
                    access,
                    MaintenancePartsSourcePreparation,
                    move |connection, current| {
                        run_maintenance_command(
                            connection,
                            current,
                            &holding,
                            &company,
                            clock.clone(),
                            &command,
                        )
                    },
                )
                .await
        } else {
            self.authorizer
                .execute_with_sources(
                    host,
                    proof,
                    selection,
                    access,
                    MaintenanceTransitionsSourcePreparation,
                    move |connection, current| {
                        run_maintenance_command(
                            connection,
                            current,
                            &holding,
                            &company,
                            clock.clone(),
                            &command,
                        )
                    },
                )
                .await
        }
    }
}

fn maintenance_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw_mode = std::env::var_os("ERPX_ASSETS_PACKAGE_ENFORCEMENT");
    resolve_assets_package_mode(
        raw_mode.as_deref().map(|value| value.to_str().unwrap_or("")),
        || Ok(ResolvedPackageEnvironment::from_trusted_runtime(
            std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
        )),
    )
}

async fn read_maintenance_purchase_projection(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    capability: &str,
    list: bool,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<Option<Value>, Error> {
    let catalogue = current_package_catalogue()?;
    let facts = PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue)
        .read(company)
        .await?;
    let decision = catalogue.purchased_capability(
        &facts.grants, company.as_str(), capability, CapabilityPurpose::History, now.get(), &facts.history,
    );
    if !mode.permits(decision) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            decision.code.as_code(),
            "This package does not permit the requested work.",
        ).into());
    }
    if list {
        return Ok(None);
    }
    let capabilities = ["assets.register", "assets.custody", "assets.maintenance", "assets.downtime", "assets.preventive", "assets.parts-costs"]
        .map(str::to_owned);
    let accesses = purchased_accesses(&catalogue, &facts, company.as_str(), &capabilities, mode, now)?;
    let purchases = accesses.into_iter().map(|(capability, access)| (
        capability,
        serde_json::json!({
            "newWork": access.new_work,
            "settleExisting": access.settle_existing,
            "history": access.history,
            "revision": access.revision,
        }),
    )).collect();
    Ok(Some(Value::Object(purchases)))
}

fn run_maintenance_command<'c, C: Clock + Send + Sync + 'static>(
    connection: &'c mut PgConnection,
    current: &'c AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    clock: Arc<C>,
    command: &MaintenanceWorkCommand,
) -> PgWorkFuture<'c, MaintenanceHttpResponse, BusinessError> {
    let holding = holding.clone();
    let company = company.clone();
    let command = command.clone();
    Box::pin(async move {
        if current.holding_id() != &holding || current.selection().workspace().company_id != company
        {
            return Err(scope().into());
        }
        current.require_permission("records.write")?;
        let mut identifiers = MaintenanceIds;
        let outcome = if matches!(
            command.input().action,
            MaintenanceChangeAction::IssuePart { .. }
        ) {
            execute_maintenance_issue_part(
                connection,
                current,
                &command,
                PackageEnforcementMode::Enforced,
                clock.as_ref(),
                clock.as_ref(),
                &mut identifiers,
            )
            .await?
        } else {
            execute_maintenance_transition(
                connection,
                current,
                &command,
                PackageEnforcementMode::Enforced,
                clock.as_ref(),
                clock.as_ref(),
                &mut identifiers,
            )
            .await?
        };
        let data = serde_json::from_str(outcome.result.as_str()).map_err(|_| {
            BusinessError::new(
                FailureKind::Conflict,
                "MAINTENANCE_RESULT_INVALID",
                "Refresh the work order before continuing.",
            )
        })?;
        Ok(MaintenanceHttpResponse {
            data,
            context: context(current),
        })
    })
}

impl<C: Clock + Send + Sync + 'static> MaintenanceService<C> {
    pub async fn preventive<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: PreventivePlanCommand,
    ) -> Result<MaintenanceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        let input = move || {
            let mut request = input()?;
            if request.company_id != expected {
                return Err(scope());
            }
            request.mutation = true;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.write".into(),
                    module: Some("maintenance".into()),
                    destination: "maintenance".into(),
                    api: true,
                },
                MaintenanceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let access = PreventivePlanAccess {
                            holding_id: current.holding_id().clone(),
                            actor_id: current.user_id().as_str().to_owned(),
                            can_review: current.has_permission("records.review"),
                            expires_at: current.expires_at(),
                        };
                        let catalogue =
                            erpx_commercial_server::public::purchases::current_package_catalogue()
                                .map_err(Error::Business)?;
                        let mut authority = PreventiveAuthority {
                            current,
                            command: &command,
                            clock: clock.as_ref(),
                            mode: PackageEnforcementMode::Enforced,
                            catalogue,
                            purchase: None,
                        };
                        let mut identifiers = MaintenanceIds;
                        let outcome = execute_preventive_plan_command(
                            company,
                            connection,
                            &access,
                            &mut authority,
                            clock.as_ref(),
                            &mut identifiers,
                            &command,
                        )
                        .await?;
                        let data: serde_json::Value = serde_json::from_str(outcome.result.as_str())
                            .map_err(|_| unavailable())?;
                        Ok(MaintenanceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

struct MaintenanceIds;
impl IdentifierSource for MaintenanceIds {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

pub struct MaintenanceBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<MaintenanceService<C>>,
}

impl<C: Clock + Send + Sync + 'static> MaintenanceBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<MaintenanceService<C>>,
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

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let (proof, mut selection) = self.context(headers)?;
        let revision = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "MAINTENANCE_CONTEXT_REQUIRED",
                    "Use the current work revision.",
                )
            })?
            .parse()
            .map_err(|_| {
                BusinessError::invalid(
                    "MAINTENANCE_CONTEXT_REQUIRED",
                    "Use the current work revision.",
                )
            })?;
        let assignment = unique_request_header(headers, "x-erpx-context-assignment")?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "MAINTENANCE_CONTEXT_REQUIRED",
                    "Choose the current assignment.",
                )
            })?
            .to_owned();
        let assignment_version =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "MAINTENANCE_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?
                .parse()
                .map_err(|_| {
                    BusinessError::invalid(
                        "MAINTENANCE_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?;
        selection.expected = Some(ExpectedWorkSelection {
            revision,
            assignment_id: AssignmentId::new(assignment)?,
            assignment_version,
        });
        selection.mutation = true;
        Ok((proof, selection))
    }
}

struct PreventiveAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    command: &'a PreventivePlanCommand,
    clock: &'a C,
    mode: erpx_commercial_server::public::purchases::PackageEnforcementMode,
    catalogue: erpx_commercial_server::public::purchases::CommercialCatalogue,
    purchase: Option<erpx_commercial_server::public::purchases::PurchaseWitness>,
}

impl<C: Clock + Sync + Send + Sync> erpx_workflow_server::public::commands::PgCommandAuthority
    for PreventiveAuthority<'_, C>
{
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &erpx_workflow_server::public::commands::WorkflowRequest,
    ) -> Result<(), Error> {
        erpx_commercial_server::public::purchases::lock_commercial_authority_sources(c).await
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        r: &erpx_workflow_server::public::commands::WorkflowRequest,
    ) -> Result<erpx_workflow_server::public::commands::CommandActor, Error> {
        self.bind(r)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        actor: &erpx_workflow_server::public::commands::CommandActor,
        r: &erpx_workflow_server::public::commands::WorkflowRequest,
        disposition: erpx_workflow_server::public::commands::CommandDisposition,
    ) -> Result<(), Error> {
        if &self.bind(r)? != actor {
            return Err(Error::Business(BusinessError::new(
                FailureKind::Conflict,
                "MAINTENANCE_PLAN_CHANGED",
                "The preventive plan changed. Reload and retry.",
            )));
        }
        use erpx_commercial_server::public::purchases::{
            CapabilityPurpose, PgCompanyPurchaseReader, PurchaseRequest,
        };
        let mut purchases = PgCompanyPurchaseReader::new(
            self.current.holding_id().clone(),
            actor.company_id.clone(),
            c,
            &self.catalogue,
        );
        let purpose = match disposition {
            erpx_workflow_server::public::commands::CommandDisposition::Execute => {
                CapabilityPurpose::NewWork
            }
            erpx_workflow_server::public::commands::CommandDisposition::Replay => {
                CapabilityPurpose::History
            }
        };
        if let Some(witness) = &self.purchase {
            purchases
                .revalidate(witness, self.clock.now())
                .await?
                .require_allowed()?;
        } else {
            self.purchase = Some(
                purchases
                    .inspect(
                        &PurchaseRequest {
                            capabilities: vec!["assets.maintenance".into()],
                            purpose,
                            mode: self.mode,
                        },
                        self.clock.now(),
                    )
                    .await?
                    .require_allowed()?
                    .clone(),
            );
        }
        Ok(())
    }
}

impl<C: Clock + Sync> PreventiveAuthority<'_, C> {
    fn bind(
        &self,
        r: &erpx_workflow_server::public::commands::WorkflowRequest,
    ) -> Result<erpx_workflow_server::public::commands::CommandActor, Error> {
        self.current.require_permission("records.write")?;
        if r.key != self.command.key().as_str()
            || r.operation != self.command.operation_name()
            || r.record_id != self.command.id().as_str()
            || r.input.as_str() != self.command.receipt_input().as_str()
        {
            return Err(Error::Business(BusinessError::new(
                FailureKind::Conflict,
                "MAINTENANCE_PLAN_CHANGED",
                "The preventive plan changed. Reload and retry.",
            )));
        }
        crate::maintenance_parts::command_actor(self.current).map_err(Error::Business)
    }
}

impl<C: Clock + Send + Sync + 'static> MaintenanceHttpBackend for MaintenanceBackend<C> {
    fn read<'a>(
        &'a self,
        request: MaintenanceHttpReadRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            if unique_request_header(request.headers, "x-erpx-maintenance-presentation")? == Some("owned")
                || unique_request_header(request.headers, "x-erpx-api-transport")? == Some("public") {
                return self.service.read_owned(request.host, proof, selection, request.kind)
                    .await.map_err(business);
            }
            match request.kind {
                MaintenanceHttpReadKind::Workspace(cursor) => self
                    .service
                    .workspace(request.host, proof, move || Ok(selection), cursor)
                    .await
                    .map_err(business),
                MaintenanceHttpReadKind::Detail(id) => self
                    .service
                    .detail(request.host, proof, move || Ok(selection), id)
                    .await
                    .map_err(business),
                MaintenanceHttpReadKind::Plans => self
                    .service
                    .plans(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business),
                MaintenanceHttpReadKind::PlanDetail(id) => self
                    .service
                    .plan_detail(request.host, proof, move || Ok(selection), id)
                    .await
                    .map_err(business),
            }
        })
    }

    fn preventive_command<'a>(
        &'a self,
        request: erpx_maintenance_server::public::http::PreventiveHttpCommandRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            self.service
                .preventive(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.command.clone(),
                )
                .await
                .map_err(business)
        })
    }

    fn downtime_evidence<'a>(
        &'a self,
        request: MaintenanceHttpDowntimeRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            if unique_request_header(request.headers, "x-erpx-maintenance-presentation")? == Some("owned")
                || unique_request_header(request.headers, "x-erpx-api-transport")? == Some("public") {
                return self.service.downtime_evidence_owned(request.host, proof, move || Ok(selection), request.query)
                    .await.map_err(business);
            }
            self.service
                .downtime_evidence(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.query,
                )
                .await
                .map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: MaintenanceHttpCommandRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            if let Some(create) = request.command.create_input() {
                return self
                    .service
                    .create(
                        request.host,
                        proof,
                        selection,
                        request.command.key().clone(),
                        create.clone(),
                    )
                    .await
                    .map_err(business);
            }
            let Some(command) = request.command.change_command() else {
                return Err(command_unavailable());
            };
            let public = unique_request_header(request.headers, "x-erpx-api-transport")? == Some("public");
            let preserve_purchase_source = public && maintenance_purchase_mode()? != PackageEnforcementMode::Disabled;
            self.service
                .command(request.host, proof, selection, command)
                .await
                .map_err(business)
                .map_err(|error| {
                    if public && !preserve_purchase_source && error.code == "ASSETS_SOURCE_NOT_FOUND" {
                        BusinessError::new(error.kind, "NOT_FOUND", "Maintenance record not found in this scope.")
                    } else {
                        error
                    }
                })
        })
    }
}
