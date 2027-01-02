//! Native Platform Administration HTTP assembly. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! provisioning, operations and command facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    permission_catalog::PermissionEdition,
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_administration_server::public::agent_evidence::{
    AgentEvidenceActor, AgentEvidenceKind,
    PgAgentEvidenceRead, agent_evidence_record, agent_evidence_workspace,
    lock_agent_evidence_sources,
};
use erpx_platform_administration_server::public::agent_evidence_http::{
    AgentEvidenceHttpBackend, AgentEvidenceHttpFuture, AgentEvidenceHttpQuery,
    AgentEvidenceHttpReadRequest, AgentEvidenceHttpResponse,
};
use erpx_platform_administration_server::public::platform_executive::{
    ExecutiveDateRangeInput, PgPlatformExecutive, PlatformExecutiveActor,
    PlatformExecutiveHttpBackend, PlatformExecutiveHttpFuture, PlatformExecutiveHttpQuery,
    PlatformExecutiveHttpReadRequest, PlatformExecutiveHttpResponse, platform_executive_snapshot,
    platform_executive_sources, require_platform_executive, validate_source_request,
};
use erpx_platform_administration_server::public::platform_operations::PlatformHttpReadRequest;
use erpx_platform_administration_server::public::platform_operations::{
    PgPlatformAdministration, PlatformActor, PlatformBillingForecastRequest,
    PlatformHoldingIdentity, PlatformHttpBackend, PlatformHttpCommand, PlatformHttpCommandRequest,
    PlatformHttpFuture, PlatformHttpResponse, PlatformHttpTarget, PlatformResourceSlot,
    platform_operations_snapshot, provision_holding, recover_dead_letter_job,
    require_platform_admin, run_holding_migration,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLATFORM_ADMINISTRATION_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_ADMINISTRATION_UNAVAILABLE",
        "The Platform Administration workspace is unavailable.",
    )
}

fn database_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_DATABASE_UNAVAILABLE",
        "Platform Administration persistence is unavailable.",
    )
}

fn forbidden_platform() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLATFORM_OPERATIONS_FORBIDDEN",
        "A current Platform assignment is required.",
    )
}

#[derive(Clone)]
enum OperationsSelection {
    Private(String),
    Public {
        rendered: Option<String>,
        cookie: Option<String>,
        provider_session: bool,
        permit_custom_role: bool,
    },
}

async fn selected_operations_assignment(
    control: &DatabasePool,
    current: &AuthorizedWorkContext,
    selection: &OperationsSelection,
    now: i64,
) -> Result<(String, String), BusinessError> {
    let OperationsSelection::Public {
        rendered,
        cookie,
        provider_session,
        permit_custom_role,
    } = selection
    else {
        let OperationsSelection::Private(id) = selection else {
            unreachable!()
        };
        let role = sqlx::query_scalar(
            "SELECT role FROM platform_assignments WHERE id=$1 AND user_id=$2
             AND revoked_at IS NULL AND valid_from <= $3 AND valid_until > $3",
        )
        .bind(id)
        .bind(current.user_id().as_str())
        .bind(now)
        .fetch_optional(control.raw())
        .await
        .map_err(|_| database_unavailable())?
        .ok_or_else(forbidden_platform)?;
        return Ok((id.clone(), role));
    };
    let user = current.user_id().as_str();
    let session = current.session_id().as_str();
    let (revoked, selected, role, published, needs_emergency): (
        bool,
        Option<String>,
        Option<String>,
        bool,
        bool,
    ) = sqlx::query_as(
        "WITH preferences AS (
           SELECT COALESCE(
             (SELECT assignment_id FROM admin_provider_contexts
              WHERE user_id=$1 AND session_id=$2 AND $3), $4,
             (SELECT platform_assignment_id FROM account_workspace_preferences WHERE user_id=$1)
           ) AS selected
         ), choice AS (
           SELECT a.id,a.role FROM platform_assignments a CROSS JOIN preferences p
           WHERE a.user_id=$1 AND a.revoked_at IS NULL AND a.valid_from<=$5 AND a.valid_until>$5
             AND left(a.role,9)='platform_' AND iam_assignment_active(a.id,$5)
             AND iam_principal_active(a.user_id,'platform',$5)
           ORDER BY (a.id=p.selected) DESC NULLS LAST,a.valid_until,a.id LIMIT 1
         )
         SELECT EXISTS(SELECT 1 FROM iam_revoked_sessions
                       WHERE user_id=$1 AND session_id=$2 AND company_id='platform'),
                (SELECT id FROM choice), (SELECT role FROM choice),
                EXISTS(SELECT 1 FROM choice JOIN iam_roles r ON r.id=choice.role
                  JOIN iam_role_revisions v ON v.company_id=r.company_id
                    AND v.role_id=r.id AND v.revision=r.published_revision
                  WHERE r.company_id IN('*','platform') AND r.status='active'),
                EXISTS(SELECT 1 FROM iam_members
                       WHERE company_id='platform' AND user_id=$1 AND login_policy='emergency')
                AND NOT EXISTS(SELECT 1 FROM iam_emergency_sessions
                  WHERE company_id='platform' AND user_id=$1 AND session_id=$2 AND expires_at>$5)",
    )
    .bind(user)
    .bind(session)
    .bind(provider_session)
    .bind(cookie)
    .bind(now)
    .fetch_one(control.raw())
    .await
    .map_err(|_| database_unavailable())?;
    if revoked {
        return Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "SESSION_REVOKED",
            "Sign in again to continue.",
        ));
    }
    let selected = (selected.zip(role)).ok_or_else(forbidden_platform)?;
    if !published {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ROLE_UNAVAILABLE",
            "This role is unavailable.",
        ));
    }
    if needs_emergency {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "EMERGENCY_ACCESS_REQUIRED",
            "Verify MFA and activate a temporary emergency session in account security.",
        ));
    }
    if rendered.as_ref().is_some_and(|id| id != &selected.0) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "PLATFORM_CONTEXT_CHANGED",
            "Your Platform role changed. Reload and review.",
        ));
    }
    if !permit_custom_role && !matches!(selected.1.as_str(), "platform_admin" | "platform_auditor")
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before submitting.",
        ));
    }
    Ok(selected)
}

fn resource_slot_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "RESOURCE_SLOT_NOT_FOUND",
        "This Holding resource slot is not configured.",
    )
}

fn holding_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Holding not found.")
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Current published permissions for the selected Platform role. The work
/// assignment holds the `manage_erpx.access` grant; the Platform-only
/// `platform.executive.read` grant lives on the separate Platform role. Read
/// the current revision from the same Control pool that resolves the
/// assignment, exactly as the retained Platform context does.
async fn platform_role_permissions(
    control: &DatabasePool,
    role: &str,
) -> Result<Vec<String>, BusinessError> {
    let permissions: Option<String> = sqlx::query_scalar(
        "SELECT v.permissions_json::text FROM iam_roles r \
         JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id \
         AND v.revision=r.published_revision \
         WHERE r.id=$1 AND r.company_id IN ('*','platform') AND r.status='active' LIMIT 1",
    )
    .bind(role)
    .fetch_optional(control.raw())
    .await
    .map_err(|_| database_unavailable())?;
    permissions
        .map(|value| {
            serde_json::from_str::<Vec<String>>(&value).map_err(|_| database_unavailable())
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

#[derive(Clone, Copy)]
struct PlatformAdministrationSources;

impl HoldingWorkSourcePreparation for PlatformAdministrationSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

pub struct PlatformAdministrationConfigurationInput {
    pub holding: HoldingId,
    pub holding_slug: String,
    pub company: CompanyId,
    pub store: Arc<PgPlatformAdministration>,
    pub slots: Vec<PlatformResourceSlot>,
    pub holdings: Vec<PlatformHoldingIdentity>,
    pub control: DatabasePool,
    pub executive: Option<Arc<PgPlatformExecutive>>,
}

#[derive(Clone)]
pub struct PlatformAdministrationConfiguration {
    holding: HoldingId,
    holding_slug: String,
    company: CompanyId,
    store: Arc<PgPlatformAdministration>,
    slots: Vec<PlatformResourceSlot>,
    holdings: Vec<PlatformHoldingIdentity>,
    forecast_holdings: Option<Arc<Vec<HoldingId>>>,
    control: DatabasePool,
    executive: Option<Arc<PgPlatformExecutive>>,
}

impl PlatformAdministrationConfiguration {
    pub fn new(input: PlatformAdministrationConfigurationInput) -> Self {
        let PlatformAdministrationConfigurationInput {
            holding,
            holding_slug,
            company,
            store,
            slots,
            holdings,
            control,
            executive,
        } = input;
        Self {
            holding,
            holding_slug,
            company,
            store,
            slots,
            holdings,
            forecast_holdings: None,
            control,
            executive,
        }
    }

    #[cfg(feature = "private-field-api")]
    pub(crate) fn with_billing_forecast_holdings(
        mut self,
        forecast_holdings: Option<Vec<HoldingId>>,
    ) -> Self {
        self.forecast_holdings = forecast_holdings.map(Arc::new);
        self
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

/// Next's server-only Platform Administration transport binds the exact work
/// and Platform assignment identities back to the rendered context. Keep this
/// shape distinct from the Agent evidence context, which has its own consumer.
fn platform_context_value(
    current: &AuthorizedWorkContext,
    holding_slug: &str,
    platform_assignment_id: &str,
    platform_role: &str,
) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "holdingSlug": holding_slug,
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "workAssignmentId": assignment.id.as_str(),
        "platformAssignmentId": platform_assignment_id,
        "platformRole": platform_role,
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

fn context_value(current: &AuthorizedWorkContext) -> Value {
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
        "edition": match current.edition() {
            PermissionEdition::Community => "community",
            PermissionEdition::Enterprise => "enterprise",
        },
        "expiresAt": current.expires_at(),
    })
}

pub struct PlatformAdministrationService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: PlatformAdministrationConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PlatformAdministrationService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: PlatformAdministrationConfiguration,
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
            permission: "manage_erpx.access".into(),
            module: Some("platform_administration".into()),
            destination: "platform_administration".into(),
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
            let request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            Ok(request)
        }
    }

    pub async fn read_operations<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        platform_assignment_id: String,
    ) -> Result<PlatformHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.read_operations_selected(
            host,
            proof,
            move || {
                let mut request = input()?;
                request.mutation = false;
                Ok(request)
            },
            OperationsSelection::Private(platform_assignment_id),
        )
        .await
    }

    async fn read_operations_selected<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: OperationsSelection,
    ) -> Result<PlatformHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let holding_slug = self.configuration.holding_slug.clone();
        let company = self.configuration.company.clone();
        let store = self.configuration.store.clone();
        let slots = self.configuration.slots.clone();
        let holdings = self.configuration.holdings.clone();
        let control = self.configuration.control.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PlatformAdministrationSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let holding_slug = holding_slug.clone();
                    let company = company.clone();
                    let store = store.clone();
                    let slots = slots.clone();
                    let holdings = holdings.clone();
                    let control = control.clone();
                    let selection = selection.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("manage_erpx.access")?;
                        let now = clock.now().get();
                        if matches!(selection, OperationsSelection::Public { .. })
                            && current.selection().assignment().scope_kind != WorkScopeKind::Holding
                        {
                            return Err(scope().into());
                        }
                        let (platform_assignment_id, role) =
                            selected_operations_assignment(&control, current, &selection, now)
                                .await?;
                        if !matches!(role.as_str(), "platform_admin" | "platform_auditor") {
                            return Err(forbidden_platform().into());
                        }
                        let actor = PlatformActor {
                            user_id: current.user_id().as_str().to_owned(),
                            assignment_id: platform_assignment_id.clone(),
                            role: role.clone(),
                        };
                        let snapshot = platform_operations_snapshot(
                            &actor,
                            store.as_ref(),
                            &holdings,
                            &slots,
                            now,
                        )
                        .await?;
                        let data = serde_json::to_value(snapshot).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "PLATFORM_REPLY_INVALID",
                                "The Platform reply could not be rendered.",
                            )
                        })?;
                        Ok(PlatformHttpResponse {
                            data,
                            context: platform_context_value(
                                current,
                                &holding_slug,
                                &platform_assignment_id,
                                &role,
                            ),
                        })
                    })
                },
            )
            .await
    }

    async fn read_customer_billing_forecast<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: OperationsSelection,
        query: Option<&str>,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        let holding = self.configuration.holding.clone();
        let control = self.configuration.control.clone();
        let customers = self.configuration.forecast_holdings.clone();
        let clock = self.clock.clone();
        let requested = url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
            .find(|(name, _)| name == "holdingId")
            .map(|(_, id)| id.into_owned());
        let unavailable = || {
            BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_BILLING_UNAVAILABLE",
                "The native Billing forecast is not configured.",
            )
        };
        self.authorizer.execute_with_sources_deferred(
            host,
            proof,
            self.input(input),
            Self::access(),
            PlatformAdministrationSources,
            move |_connection, current| {
                let company = company.clone();
                let holding = holding.clone();
                let control = control.clone();
                let customers = customers.clone();
                let selection = selection.clone();
                let requested = requested.clone();
                let now = clock.now().get();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                        || current.selection().assignment().scope_kind != WorkScopeKind::Holding
                    {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "MANAGE_ERPX_FORBIDDEN",
                            "The selected ERPX Holding role cannot access Manage ERPX.",
                        ).into());
                    }
                    current.require_permission("manage_erpx.access")?;
                    let (_, role) = selected_operations_assignment(&control, current, &selection, now).await?;
                    if !matches!(role.as_str(), "platform_admin" | "platform_auditor") {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "FORBIDDEN",
                            "Platform billing permission required.",
                        ).into());
                    }
                    let id = requested.as_deref()
                        .filter(|id| !id.is_empty() && *id != "h003")
                        .ok_or_else(|| BusinessError::invalid("HOLDING_REQUIRED", "Select a Customer Holding."))?;
                    let target = customers.as_ref().ok_or_else(unavailable)?.iter()
                        .find(|holding| holding.as_str() == id)
                        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Customer Holding not found."))?;
                    let mut connection = control.raw().acquire().await.map_err(|_| unavailable())?;
                    let baseline = erpx_billing_server::public::forecast_read::read_seat_forecast_baseline(
                        &mut connection, target, now,
                    ).await.map_err(|error| match error {
                        PgTransactionError::Business(_) => error,
                        PgTransactionError::Persistence(_) => BusinessError::new(
                            FailureKind::Unavailable,
                            "NATIVE_BILLING_UNAVAILABLE",
                            "The native Billing forecast is unavailable.",
                        ).into(),
                    })?;
                    Ok(baseline.to_wire()?)
                })
            },
        ).await
    }

    pub async fn read_executive<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        platform_assignment_id: String,
        query: PlatformExecutiveHttpQuery,
    ) -> Result<PlatformExecutiveHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let holding_slug = self.configuration.holding_slug.clone();
        let company = self.configuration.company.clone();
        let store = self
            .configuration
            .executive
            .clone()
            .ok_or_else(unavailable)?;
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PlatformAdministrationSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let holding_slug = holding_slug.clone();
                    let company = company.clone();
                    let store = store.clone();
                    let platform_assignment_id = platform_assignment_id.clone();
                    let query = query.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("manage_erpx.access")?;
                        let now = clock.now().get();
                        let role: String = sqlx::query_scalar(
                            "SELECT role FROM platform_assignments WHERE id=$1 AND user_id=$2 \
                             AND revoked_at IS NULL AND valid_from <= $3 AND valid_until > $3",
                        )
                        .bind(&platform_assignment_id)
                        .bind(current.user_id().as_str())
                        .bind(now)
                        .fetch_optional(store.control().raw())
                        .await
                        .map_err(|_| database_unavailable())?
                        .ok_or_else(forbidden_platform)?;
                        let mut permissions = current.command_iam_metadata().permissions.clone();
                        permissions
                            .extend(platform_role_permissions(store.control(), &role).await?);
                        let actor = PlatformExecutiveActor {
                            user_id: current.user_id().as_str().to_owned(),
                            assignment_id: platform_assignment_id.clone(),
                            role,
                            permissions,
                        };
                        require_platform_executive(&actor)?;
                        let data = match query.metric.as_deref() {
                            Some(metric) => {
                                let request = validate_source_request(
                                    metric,
                                    query.group.as_deref().unwrap_or_default(),
                                    query.from.as_deref().unwrap_or_default(),
                                    query.to.as_deref().unwrap_or_default(),
                                    query.page.as_deref(),
                                )?;
                                let sources =
                                    platform_executive_sources(&actor, store.as_ref(), &request)
                                        .await?;
                                serde_json::to_value(sources)
                            }
                            None => {
                                let filters = if query.from.is_some() || query.to.is_some() {
                                    Some(ExecutiveDateRangeInput {
                                        from: query.from.clone(),
                                        to: query.to.clone(),
                                    })
                                } else {
                                    None
                                };
                                let snapshot = platform_executive_snapshot(
                                    &actor,
                                    store.as_ref(),
                                    filters.as_ref(),
                                    now,
                                )
                                .await?;
                                serde_json::to_value(snapshot)
                            }
                        }
                        .map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "PLATFORM_EXECUTIVE_REPLY_INVALID",
                                "The Platform Executive reply could not be rendered.",
                            )
                        })?;
                        Ok(PlatformExecutiveHttpResponse {
                            data,
                            context: platform_context_value(
                                current,
                                &holding_slug,
                                &platform_assignment_id,
                                &actor.role,
                            ),
                        })
                    })
                },
            )
            .await
    }

    pub async fn command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        platform_assignment_id: String,
        key: String,
        command: PlatformHttpCommand,
    ) -> Result<PlatformHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.command_selected(
            host,
            proof,
            move || {
                let mut request = input()?;
                request.mutation = false;
                Ok(request)
            },
            OperationsSelection::Private(platform_assignment_id),
            Some(key),
            command,
        )
        .await
    }

    async fn command_selected<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: OperationsSelection,
        key: Option<String>,
        command: PlatformHttpCommand,
    ) -> Result<PlatformHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let holding_slug = self.configuration.holding_slug.clone();
        let company = self.configuration.company.clone();
        let store = self.configuration.store.clone();
        let slots = self.configuration.slots.clone();
        let holdings = self.configuration.holdings.clone();
        let control = self.configuration.control.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PlatformAdministrationSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let holding_slug = holding_slug.clone();
                    let company = company.clone();
                    let store = store.clone();
                    let slots = slots.clone();
                    let holdings = holdings.clone();
                    let control = control.clone();
                    let selection = selection.clone();
                    let key = key.clone();
                    let command = command.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("manage_erpx.access")?;
                        let now = clock.now().get();
                        if matches!(selection, OperationsSelection::Public { .. })
                            && current.selection().assignment().scope_kind != WorkScopeKind::Holding
                        {
                            return Err(scope().into());
                        }
                        let (platform_assignment_id, role) =
                            selected_operations_assignment(&control, current, &selection, now)
                                .await?;
                        if !matches!(role.as_str(), "platform_admin" | "platform_auditor") {
                            return Err(forbidden_platform().into());
                        }
                        let actor = PlatformActor {
                            user_id: current.user_id().as_str().to_owned(),
                            assignment_id: platform_assignment_id.clone(),
                            role: role.clone(),
                        };
                        let (key, command) = match command {
                            PlatformHttpCommand::PublicProvision(command) => {
                                let (key, input) = command.parse()?;
                                require_platform_admin(&actor)?;
                                let slot = slots
                                    .iter()
                                    .find(|slot| slot.id == input.holding_id)
                                    .ok_or_else(resource_slot_not_found)?;
                                (
                                    key.as_str().to_owned(),
                                    PlatformHttpCommand::Provision(
                                        input.with_configured_slot(slot),
                                    ),
                                )
                            }
                            other => (
                                key.ok_or_else(|| {
                                    BusinessError::invalid(
                                        "COMMAND_KEY_REQUIRED",
                                        "Idempotency-Key is required.",
                                    )
                                })?,
                                other,
                            ),
                        };
                        let data = match command {
                            PlatformHttpCommand::PublicProvision(_) => unreachable!(),
                            PlatformHttpCommand::Provision(input) => {
                                let slot = slots
                                    .iter()
                                    .find(|slot| slot.id == input.holding_id)
                                    .cloned()
                                    .ok_or_else(resource_slot_not_found)?;
                                let result = provision_holding(
                                    &actor,
                                    store.as_ref(),
                                    &slot,
                                    &input,
                                    &key,
                                    now,
                                )
                                .await?;
                                serde_json::to_value(result).map_err(|_| {
                                    BusinessError::new(
                                        FailureKind::Unavailable,
                                        "PLATFORM_REPLY_INVALID",
                                        "The Platform reply could not be rendered.",
                                    )
                                })?
                            }
                            PlatformHttpCommand::Recover { holding_id, input } => {
                                let target = holdings
                                    .iter()
                                    .find(|holding| holding.id == holding_id)
                                    .cloned()
                                    .ok_or_else(holding_not_found)?;
                                let result = recover_dead_letter_job(
                                    &actor,
                                    store.as_ref(),
                                    &target,
                                    &input,
                                    &key,
                                    now,
                                )
                                .await?;
                                serde_json::to_value(result).map_err(|_| {
                                    BusinessError::new(
                                        FailureKind::Unavailable,
                                        "PLATFORM_REPLY_INVALID",
                                        "The Platform reply could not be rendered.",
                                    )
                                })?
                            }
                            PlatformHttpCommand::Migrate(input) => {
                                require_platform_admin(&actor)?;
                                let target = holdings
                                    .iter()
                                    .find(|holding| holding.id == input.holding_id)
                                    .cloned()
                                    .ok_or_else(holding_not_found)?;
                                let result = run_holding_migration(
                                    &actor,
                                    store.as_ref(),
                                    &target,
                                    &input,
                                    &key,
                                    now,
                                )
                                .await?;
                                serde_json::to_value(result).map_err(|_| {
                                    BusinessError::new(
                                        FailureKind::Unavailable,
                                        "PLATFORM_REPLY_INVALID",
                                        "The Platform reply could not be rendered.",
                                    )
                                })?
                            }
                        };
                        Ok(PlatformHttpResponse {
                            data,
                            context: platform_context_value(
                                current,
                                &holding_slug,
                                &platform_assignment_id,
                                &role,
                            ),
                        })
                    })
                },
            )
            .await
    }
}

#[derive(Clone, Copy)]
enum PublicPlatformOperation {
    ProvisionRead,
    ProvisionWrite,
    CustomerBillingForecast,
}

pub struct PlatformAdministrationBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<PlatformAdministrationService<C>>,
}

impl<C: Clock + Send + Sync + 'static> PlatformAdministrationBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<PlatformAdministrationService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn public_context(
        &self,
        host: &str,
        headers: &HeaderMap,
        operation: PublicPlatformOperation,
    ) -> Result<
        (
            DeviceProof,
            impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
            OperationsSelection,
        ),
        BusinessError,
    > {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if self.service.configuration.holding.as_str() != "h003"
            || !matches!(inbound.audience(), RequestAudience::Holding { .. })
        {
            return Err(not_found());
        }
        let rendered = unique_header(
            headers,
            HeaderName::from_static("x-erpx-platform-assignment"),
        )?
        .map(str::to_owned);
        let cookie = unique_header(headers, HeaderName::from_static("cookie"))?
            .unwrap_or_default()
            .split(';')
            .filter_map(|item| item.trim().split_once('='))
            .find(|(name, _)| *name == "erpx_assignment_platform")
            .map(|(_, value)| {
                let raw = format!("v={}", value.replace('+', "%2B"));
                url::form_urlencoded::parse(raw.as_bytes())
                    .next()
                    .map(|(_, value)| value.into_owned())
                    .unwrap_or_default()
            });
        let captured = CapturedHoldingMutation::capture(headers, None, None);
        let company = self.service.company().clone();
        let mutation = matches!(operation, PublicPlatformOperation::ProvisionWrite);
        let forecast = matches!(operation, PublicPlatformOperation::CustomerBillingForecast);
        let missing_platform = mutation && rendered.is_none();
        let workspace = move || {
            if missing_platform {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "WORK_CONTEXT_CHANGED",
                    "Reload Manage ERPX before submitting.",
                ));
            }
            if mutation {
                captured.resolve()
            } else {
                captured.resolve_read(company)
            }
        };
        Ok((
            inbound.into_proof(),
            workspace,
            OperationsSelection::Public {
                rendered,
                cookie,
                provider_session: forecast || host == "admin.jesadakorn.com",
                permit_custom_role: forecast,
            },
        ))
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest, String), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let platform_assignment_id = unique_header(
            headers,
            HeaderName::from_static("x-erpx-platform-assignment"),
        )?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Forbidden,
                "PLATFORM_AUTHORITY_REQUIRED",
                "Your selected Platform assignment is unavailable.",
            )
        })?
        .to_owned();
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
            platform_assignment_id,
        ))
    }
}

use erpx_platform_administration_server::public::platform_operations_projection::{
    PlatformOperationsProjectionHttpBackend, PlatformOperationsProjectionHttpFuture,
    PlatformOperationsProjectionHttpReadRequest, PlatformOperationsProjectionHttpResponse,
};
use erpx_platform_runtime_server::public::http_support::HeaderName;

impl<C: Clock + Send + Sync + 'static> PlatformOperationsProjectionHttpBackend
    for PlatformAdministrationBackend<C>
{
    fn read<'a>(
        &'a self,
        request: PlatformOperationsProjectionHttpReadRequest<'a>,
    ) -> PlatformOperationsProjectionHttpFuture<'a, PlatformOperationsProjectionHttpResponse> {
        Box::pin(async move {
            let (proof, selection, platform_assignment_id) = self.context(request.headers)?;
            self.service
                .read_operations(
                    request.host,
                    proof,
                    move || Ok(selection),
                    platform_assignment_id,
                )
                .await
                .map(|response| PlatformOperationsProjectionHttpResponse {
                    data: response.data,
                    context: response.context,
                })
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PlatformHttpBackend for PlatformAdministrationBackend<C> {
    fn read<'a>(
        &'a self,
        request: PlatformHttpReadRequest<'a>,
    ) -> PlatformHttpFuture<'a, PlatformHttpResponse> {
        Box::pin(async move {
            if request.provision {
                let (proof, workspace, selection) = self.public_context(
                    request.host,
                    request.headers,
                    PublicPlatformOperation::ProvisionRead,
                )?;
                return self
                    .service
                    .read_operations_selected(request.host, proof, workspace, selection)
                    .await
                    .map_err(business);
            }
            let (proof, selection, platform_assignment_id) = self.context(request.headers)?;
            self.service
                .read_operations(
                    request.host,
                    proof,
                    move || Ok(selection),
                    platform_assignment_id,
                )
                .await
                .map_err(business)
        })
    }

    fn supports_customer_billing_forecast(&self) -> bool {
        self.service.configuration.holding.as_str() == "h003"
    }

    fn billing_forecast<'a>(
        &'a self,
        request: PlatformBillingForecastRequest<'a>,
    ) -> PlatformHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, workspace, selection) = self.public_context(
                request.host,
                request.headers,
                PublicPlatformOperation::CustomerBillingForecast,
            )?;
            self.service
                .read_customer_billing_forecast(
                    request.host,
                    proof,
                    workspace,
                    selection,
                    request.query,
                )
                .await
                .map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: PlatformHttpCommandRequest<'a>,
    ) -> PlatformHttpFuture<'a, PlatformHttpResponse> {
        Box::pin(async move {
            if matches!(&request.command, PlatformHttpCommand::PublicProvision(_)) {
                let (proof, workspace, selection) = self.public_context(
                    request.host,
                    request.headers,
                    PublicPlatformOperation::ProvisionWrite,
                )?;
                return self
                    .service
                    .command_selected(
                        request.host,
                        proof,
                        workspace,
                        selection,
                        None,
                        request.command,
                    )
                    .await
                    .map_err(business);
            }
            let (proof, selection, platform_assignment_id) = self.context(request.headers)?;
            let key = request
                .key
                .ok_or_else(|| {
                    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
                })?
                .as_str()
                .to_owned();
            let command = request.command.clone();
            self.service
                .command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    platform_assignment_id,
                    key,
                    command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PlatformExecutiveHttpBackend
    for PlatformAdministrationBackend<C>
{
    fn read<'a>(
        &'a self,
        request: PlatformExecutiveHttpReadRequest<'a>,
    ) -> PlatformExecutiveHttpFuture<'a, PlatformExecutiveHttpResponse> {
        Box::pin(async move {
            let (proof, selection, platform_assignment_id) = self.context(request.headers)?;
            self.service
                .read_executive(
                    request.host,
                    proof,
                    move || Ok(selection),
                    platform_assignment_id,
                    request.query.clone(),
                )
                .await
                .map_err(business)
        })
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<PlatformHttpTarget>) -> Result<axum::Router, BusinessError> {
    erpx_platform_administration_server::public::platform_operations::platform_router(targets)
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "PLATFORM_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                BusinessError::new(
                    FailureKind::InvalidInput,
                    "PLATFORM_REQUEST_INVALID",
                    "Use a valid request header.",
                )
            })
        })
        .transpose()
}

#[derive(Clone, Copy)]
struct AgentEvidenceSources;

impl HoldingWorkSourcePreparation for AgentEvidenceSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct AgentEvidenceConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl AgentEvidenceConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }

    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }
}

pub struct AgentEvidenceService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: AgentEvidenceConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> AgentEvidenceService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: AgentEvidenceConfiguration,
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
            module: Some("agent".into()),
            destination: "agent_evidence".into(),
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

    pub async fn read_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<AgentEvidenceHttpResponse, Error>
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
                AgentEvidenceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now().get();
                        let actor = AgentEvidenceActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: company.as_str().to_owned(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        lock_agent_evidence_sources(connection).await?;
                        let mut repository = PgAgentEvidenceRead::new(connection);
                        let workspace =
                            agent_evidence_workspace(&actor, &mut repository, now).await?;
                        let data = serde_json::to_value(workspace).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "AGENT_EVIDENCE_REPLY_INVALID",
                                "The Agent evidence reply could not be rendered.",
                            )
                        })?;
                        Ok(AgentEvidenceHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn read_record<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        kind: AgentEvidenceKind,
        id: String,
    ) -> Result<AgentEvidenceHttpResponse, Error>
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
                AgentEvidenceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now().get();
                        let actor = AgentEvidenceActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: company.as_str().to_owned(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        lock_agent_evidence_sources(connection).await?;
                        let mut repository = PgAgentEvidenceRead::new(connection);
                        let record =
                            agent_evidence_record(&actor, kind, &id, &mut repository, now).await?;
                        let data = serde_json::to_value(record).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "AGENT_EVIDENCE_REPLY_INVALID",
                                "The Agent evidence reply could not be rendered.",
                            )
                        })?;
                        Ok(AgentEvidenceHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct AgentEvidenceBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<AgentEvidenceService<C>>,
}

impl<C: Clock + Send + Sync + 'static> AgentEvidenceBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<AgentEvidenceService<C>>,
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
        let selection = CapturedHoldingMutation::capture(headers, branch, department);
        let request = selection.resolve_read(self.service.company().clone())?;
        Ok((inbound.into_proof(), request))
    }
}

impl<C: Clock + Send + Sync + 'static> AgentEvidenceHttpBackend for AgentEvidenceBackend<C> {
    fn read<'a>(
        &'a self,
        request: AgentEvidenceHttpReadRequest<'a>,
    ) -> AgentEvidenceHttpFuture<'a, AgentEvidenceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match request.query {
                AgentEvidenceHttpQuery::Workspace => self
                    .service
                    .read_workspace(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business),
                AgentEvidenceHttpQuery::Record(query) => {
                    let kind = query.kind;
                    let id = query.id.clone();
                    self.service
                        .read_record(request.host, proof, move || Ok(selection), kind, id)
                        .await
                        .map_err(business)
                }
            }
        })
    }
}
