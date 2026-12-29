//! Native Identity Access assignment HTTP mount. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! assignment workspace and withdrawal facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_files_server::public::provisioning_evidence::{
    ProvisioningEvidenceBindingRequest, prepare_attachment_binding,
};
use erpx_identity_access_server::public::directory_field_mapping_postgres::{
    FieldSnapshot, FieldSyncEffects, FieldSyncFuture, load_prepared_field_sync,
    preview_mapped_fields, sync_from_prepared,
};
use erpx_identity_access_server::public::directory_operation::{
    AutomationConfiguration, DirectoryOperationHttpBackend, DirectoryOperationHttpCommand,
    DirectoryOperationHttpFuture, DirectoryOperationHttpRequest, DirectoryOperationHttpResponse,
    SubmitChangeInput, apply_operation_review, cancel_operation, configure_automation,
    directory_automation_data, parse_change, preview_change, refresh_inventory, retry_operation,
    submit_change,
};
use erpx_identity_access_server::public::iam_roles::{
    IamRoleActor,
    PgIamRolesReviews, cancel_access_review_campaign,
    decide_access_review_item, decide_review, save_role, start_access_review,
};
use erpx_identity_access_server::public::iam_roles_http::{
    IamRolesReviewsHttpBackend, IamRolesReviewsHttpCommand, IamRolesReviewsHttpFuture,
    IamRolesReviewsHttpRequest, IamRolesReviewsHttpResponse,
};
use erpx_identity_access_server::public::people_access::{
    PeopleAccessActor, PgPeopleRelationships, RELATIONSHIP_MANAGE_PERMISSION, apply_relationship,
    preview_relationship,
};
use erpx_identity_access_server::public::people_access_http::{
    PeopleRelationshipsHttpBackend, PeopleRelationshipsHttpCommand, PeopleRelationshipsHttpFuture,
    PeopleRelationshipsHttpRequest, PeopleRelationshipsHttpResponse,
};
use erpx_identity_access_server::public::people_grants::{
    ACCESS_APPLY_PERMISSION, DirectInvitationDelivery, PeopleGrantActor, PgPeopleGrants,
    apply_grant_change, direct_invitation_token_hash, preview_grant_change, read_direct_invitation,
    stage_direct_invitation_delivery,
};
use erpx_identity_access_server::public::people_grants_http::{
    PeopleGrantsHttpBackend, PeopleGrantsHttpCommand, PeopleGrantsHttpFuture,
    PeopleGrantsHttpRequest, PeopleGrantsHttpResponse,
};
use erpx_identity_access_server::public::people_snapshot::{
    PeopleSnapshotScope, load_access_snapshot, load_relationships_snapshot,
};
use erpx_identity_access_server::public::permission_catalog::permission_catalog;
use erpx_identity_access_server::public::position_gpo::{
    FreshMfa, PgPositionGpo, PgPositionGpoDirectory, PositionGpoHttpBackend,
    PositionGpoHttpCommand, PositionGpoHttpFuture, PositionGpoHttpRequest, PositionGpoHttpResponse,
    PositionGpoRepository, ReqwestConnector, mark_position_gpo_not_required, position_gpo_overview,
    preview_position_gpo, preview_unmap_position_gpo, publish_position_gpo, retry_position_gpo,
    retry_position_gpo_config, unmap_position_gpo,
};
use erpx_identity_access_server::public::provisioning_evidence::{
    EvidencePrepareRequest, ProvisioningEvidenceFiles, ProvisioningEvidenceFuture,
    bind_provisioning_evidence,
};
use erpx_identity_access_server::public::technology_evidence_http::{
    TechnologyEvidenceHttpBackend, TechnologyEvidenceHttpCommand, TechnologyEvidenceHttpFuture,
    TechnologyEvidenceHttpRequest, TechnologyEvidenceHttpResponse,
};
use erpx_identity_access_server::public::technology_http::{
    TechnologyHttpBackend, TechnologyHttpCommand, TechnologyHttpFuture, TechnologyHttpRequest,
    TechnologyHttpResponse,
};
use erpx_identity_access_server::public::technology_postgres::{
    apply_provisioning, preview_provisioning, retry_provisioning, technology_overview,
};
use erpx_identity_access_server::public::user_management::{
    UserManagementActor, UserManagementHttpBackend, UserManagementHttpCommand,
    UserManagementHttpFuture, UserManagementHttpRequest, UserManagementHttpResponse,
    apply_management_review, decide_management_review, management_command, management_read,
    reconcile_management,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    account_security::MFA_FRESH_MS,
    assignment::{
        AssignmentActor, AssignmentRevocation, PgIdentityAssignments, assignment_workspace,
        revoke_assignment,
    },
    assignment_http::{
        IamAssignmentHttpBackend, IamAssignmentHttpCommand, IamAssignmentHttpFuture,
        IamAssignmentHttpRequest, IamAssignmentHttpResponse, IamAssignmentHttpTarget,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeSet;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "IDENTITY_ACCESS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IDENTITY_ACCESS_UNAVAILABLE",
        "The Identity Access workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct IdentityAccessSources;

impl HoldingWorkSourcePreparation for IdentityAccessSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct IdentityAccessConfiguration {
    holding: HoldingId,
    companies: Arc<BTreeSet<CompanyId>>,
}

impl IdentityAccessConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            companies: Arc::new(BTreeSet::from([company])),
        }
    }

    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            holding,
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
        &self.holding == holding && self.companies.contains(company)
    }
}

fn context_company(
    companies: &BTreeSet<CompanyId>,
    headers: &HeaderMap,
) -> Result<CompanyId, BusinessError> {
    if companies.len() == 1 {
        return Ok(companies.first().cloned().ok_or_else(scope)?);
    }
    if companies.is_empty() {
        return Err(scope());
    }
    let value = unique_request_header(headers, "x-erpx-context-company")?
        .ok_or_else(scope)?;
    let company = CompanyId::new(value).map_err(|_| scope())?;
    if !companies.contains(&company) {
        return Err(scope());
    }
    Ok(company)
}

fn assignment_actor(current: &AuthorizedWorkContext) -> Result<AssignmentActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let iam = current.command_iam_metadata();
    let scope_kind = match assignment.scope_kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    };
    Ok(AssignmentActor {
        user_id: current.user_id().clone(),
        session_id: current.session_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        scope_kind: scope_kind.to_owned(),
        scope_node_id: assignment.scope_node_id.clone(),
        role: Some(assignment.role.clone()),
        role_revision: Some(iam.role_revision),
        assignment_version: Some(assignment.version),
        identity_version: Some(iam.identity_version),
        authority_revision: Some(selected.revision()),
        permissions: iam.permissions.clone(),
        person_user_ids: iam.person_user_ids.clone(),
        emergency_until: iam.emergency_until,
        expires_at: current.expires_at(),
        platform: false,
    })
}

fn iam_role_actor(current: &AuthorizedWorkContext) -> Result<IamRoleActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let iam = current.command_iam_metadata();
    let scope_kind = match assignment.scope_kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    };
    Ok(IamRoleActor {
        user_id: current.user_id().clone(),
        session_id: current.session_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        scope_kind: scope_kind.to_owned(),
        scope_node_id: assignment.scope_node_id.clone(),
        role: Some(assignment.role.clone()),
        role_revision: Some(iam.role_revision),
        assignment_version: Some(assignment.version),
        identity_version: Some(iam.identity_version),
        authority_revision: Some(selected.revision()),
        permissions: iam.permissions.clone(),
        grantable_permissions: iam.grantable_permissions.clone(),
        person_user_ids: iam.person_user_ids.clone(),
        person_id: iam.person_id.clone(),
        platform: false,
        emergency_until: iam.emergency_until,
        expires_at: current.expires_at(),
    })
}

fn management_actor(current: &AuthorizedWorkContext) -> Result<UserManagementActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let iam = current.command_iam_metadata();
    Ok(UserManagementActor {
        user_id: current.user_id().as_str().to_owned(),
        session_id: current.session_id().as_str().to_owned(),
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .to_owned(),
        scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        role: assignment.role.clone(),
        permissions: iam.permissions.clone(),
        grantable_permissions: iam.grantable_permissions.clone(),
        platform: false,
        expires_at: current.expires_at(),
    })
}

fn directory_operation_route_access(
    command: &DirectoryOperationHttpCommand,
) -> WorkAuthorizationRequest {
    let permission = match command {
        DirectoryOperationHttpCommand::Read => WorkPermissionRequirement::Exact("iam.read".into()),
        DirectoryOperationHttpCommand::Submit { direct: true, .. }
        | DirectoryOperationHttpCommand::Retry { .. } => {
            WorkPermissionRequirement::Exact("iam.directory.apply".into())
        }
        DirectoryOperationHttpCommand::ApplyReview { .. } => {
            WorkPermissionRequirement::Exact("iam.review".into())
        }
        _ => WorkPermissionRequirement::Exact("iam.directory.manage".into()),
    };
    WorkAuthorizationRequest {
        permission,
        module: Some("identity_access".into()),
        destination: "iam".into(),
        api: true,
    }
}

/// Same-connection field-sync effects: preview/save run through the
/// native user-management commands and directory preview/submit on the
/// caller's transaction (retained TS single-request flow). The
/// authorize re-check reloads the snapshot and re-plans on the same
/// connection, comparing the reviewed token.
/// Provisioning-evidence files port: adapts the Identity Access
/// request to the Files generic prepare on the caller's serializable
/// unit (owner holds Company scope + fresh MFA upstream).
pub struct FilesProvisioningEvidenceFiles {
    company_id: String,
    actor_id: String,
    now: i64,
}

impl FilesProvisioningEvidenceFiles {
    pub fn new(company_id: String, actor_id: String, now: i64) -> Self {
        Self {
            company_id,
            actor_id,
            now,
        }
    }
}

impl ProvisioningEvidenceFiles for FilesProvisioningEvidenceFiles {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a EvidencePrepareRequest,
    ) -> ProvisioningEvidenceFuture<'a, Value> {
        Box::pin(async move {
            let files_request = ProvisioningEvidenceBindingRequest {
                attachment_set_ids: request.attachment_set_ids.clone(),
                target_type: request.target_type.to_owned(),
                binding_type: request.binding_type.to_owned(),
                purpose: request.purpose.to_owned(),
                component_kind: "action".to_owned(),
                component_ref: Some(request.component_ref.to_owned()),
                target_id: request.target_id.clone(),
                expected_version: request.expected_version,
                command_id: request.command_id.clone(),
                binding_id: request.binding_id.clone(),
                company_id: self.company_id.clone(),
                actor_id: self.actor_id.clone(),
                now: self.now,
            };
            let prepared = prepare_attachment_binding(connection, &files_request)
                .await
                .map_err(business)?;
            Ok(prepared.manifest_value())
        })
    }
}

struct FieldSyncConnectionEffects<'c> {
    connection: std::sync::Mutex<Option<&'c mut PgConnection>>,
    actor: UserManagementActor,
    now: i64,
    fresh: bool,
}

impl<'c> FieldSyncConnectionEffects<'c> {
    fn take(&self) -> Option<&'c mut PgConnection> {
        self.connection
            .lock()
            .expect("field sync connection")
            .take()
    }

    fn put_back(&self, connection: &'c mut PgConnection) {
        if self
            .connection
            .lock()
            .expect("field sync connection")
            .replace(connection)
            .is_some()
        {
            // Sync flow is sequential; a second live call never holds the
            // slot. Drop the displaced connection rather than overwrite.
        }
    }
}

impl FieldSyncEffects for FieldSyncConnectionEffects<'_> {
    fn preview_values<'a>(&'a self, change: &'a Value) -> FieldSyncFuture<'a, Value> {
        Box::pin(async move {
            let Some(connection) = self.take() else {
                return Err(unavailable());
            };
            let result = management_command(
                &mut *connection,
                &self.actor,
                change.clone(),
                "",
                true,
                None,
                self.now,
            )
            .await;
            self.put_back(connection);
            result.map_err(business)
        })
    }

    fn apply_values<'a>(
        &'a self,
        change: &'a Value,
        idempotency_key: &'a str,
        preview_token: &'a str,
    ) -> FieldSyncFuture<'a, Value> {
        Box::pin(async move {
            let Some(connection) = self.take() else {
                return Err(unavailable());
            };
            let result = management_command(
                &mut *connection,
                &self.actor,
                change.clone(),
                idempotency_key,
                false,
                Some(preview_token),
                self.now,
            )
            .await;
            self.put_back(connection);
            result.map_err(business)
        })
    }

    fn authorize_recheck<'a>(
        &'a self,
        input: &'a erpx_identity_access_server::public::directory_field_mapping::FieldSyncInput,
        expected_token: &'a str,
        _authorize_key: &'a str,
    ) -> FieldSyncFuture<'a, ()> {
        Box::pin(async move {
            let Some(connection) = self.take() else {
                return Err(unavailable());
            };
            let result = async {
                let snapshot_value = management_read(&mut *connection, &self.actor, self.now)
                    .await
                    .map_err(business)?;
                let snapshot = FieldSnapshot::from_management_snapshot(&snapshot_value)?;
                let prepared =
                    load_prepared_field_sync(&mut *connection, &self.actor, input, &snapshot)
                        .await
                        .map_err(business)?;
                if prepared.token == expected_token {
                    Ok(())
                } else {
                    Err(BusinessError::new(
                        FailureKind::Conflict,
                        "MAPPING_PREVIEW_CHANGED",
                        "Directory mappings changed.",
                    ))
                }
            }
            .await;
            self.put_back(connection);
            result
        })
    }

    fn preview_directory<'a>(
        &'a self,
        change: &'a erpx_identity_access_server::public::directory_operation::DirectoryChangeInput,
    ) -> FieldSyncFuture<'a, Value> {
        Box::pin(async move {
            let Some(connection) = self.take() else {
                return Err(unavailable());
            };
            let result =
                preview_change(&mut *connection, &self.actor, change.clone(), self.now).await;
            self.put_back(connection);
            result.map_err(business)
        })
    }

    fn submit_directory<'a>(
        &'a self,
        change: &'a erpx_identity_access_server::public::directory_operation::DirectoryChangeInput,
        preview_token: &'a str,
        idempotency_key: &'a str,
    ) -> FieldSyncFuture<'a, Value> {
        Box::pin(async move {
            let Some(connection) = self.take() else {
                return Err(unavailable());
            };
            let result = submit_change(
                &mut *connection,
                SubmitChangeInput {
                    actor: &self.actor,
                    input: change.clone(),
                    token: preview_token,
                    key: idempotency_key,
                    direct: false,
                    fresh: self.fresh,
                    now: self.now,
                },
            )
            .await;
            self.put_back(connection);
            result.map_err(business)
        })
    }
}

fn technology_route_access(command: &TechnologyHttpCommand) -> WorkAuthorizationRequest {
    let permission = match command {
        TechnologyHttpCommand::Overview => WorkPermissionRequirement::Exact("iam.read".into()),
        TechnologyHttpCommand::Preview { .. }
        | TechnologyHttpCommand::Apply { .. }
        | TechnologyHttpCommand::Retry { .. }
        | TechnologyHttpCommand::DirectorySubmit { direct: true, .. }
        | TechnologyHttpCommand::DirectoryRetry { .. } => {
            WorkPermissionRequirement::Exact("iam.directory.apply".into())
        }
        _ => WorkPermissionRequirement::Exact("iam.directory.manage".into()),
    };
    WorkAuthorizationRequest {
        permission,
        module: Some("identity_access".into()),
        destination: "technology".into(), // D2-A; D2-B would be "iam"
        api: true,
    }
}

fn management_route_access(command: &UserManagementHttpCommand) -> WorkAuthorizationRequest {
    let permission = match command {
        UserManagementHttpCommand::Read => WorkPermissionRequirement::Exact("iam.read".into()),
        UserManagementHttpCommand::DecideReview { .. } => {
            WorkPermissionRequirement::Exact("iam.review".into())
        }
        _ => WorkPermissionRequirement::AnyOf(vec![
            "iam.manage".into(),
            "iam.directory.manage".into(),
            "iam.attributes.manage".into(),
            "people.custom_attributes.write".into(),
            "people.manage".into(),
            "organization.manage".into(),
        ]),
    };
    WorkAuthorizationRequest {
        permission,
        module: Some("identity_access".into()),
        destination: "iam".into(),
        api: true,
    }
}

fn snapshot_scope(
    current: &AuthorizedWorkContext,
    company_id: String,
    assignment_id: String,
    scope_kind: String,
    permissions: Vec<String>,
    now: i64,
) -> PeopleSnapshotScope {
    PeopleSnapshotScope {
        company_id,
        assignment_id,
        scope_kind,
        permissions,
        grantable_permissions: current.command_iam_metadata().grantable_permissions.clone(),
        now,
    }
}

async fn control_connection(
    control: &Option<DatabasePool>,
) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, BusinessError> {
    let pool = control.as_ref().ok_or_else(unavailable)?;
    pool.raw().acquire().await.map_err(|_| unavailable())
}

fn people_actor(current: &AuthorizedWorkContext) -> PeopleAccessActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    PeopleAccessActor {
        user_id: current.user_id().clone(),
        session_id: current.session_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        assignment_id: assignment.id.clone(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .to_owned(),
        permissions: current.command_iam_metadata().permissions.clone(),
        platform: false,
        expires_at: current.expires_at(),
    }
}

fn grant_actor(current: &AuthorizedWorkContext) -> PeopleGrantActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    PeopleGrantActor {
        user_id: current.user_id().as_str().to_owned(),
        session_id: current.session_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .to_owned(),
        permissions: current.command_iam_metadata().permissions.clone(),
        platform: false,
        expires_at: current.expires_at(),
    }
}

fn delivery_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_PEOPLE_ACCESS_DELIVERY_UNAVAILABLE",
        "The invitation delivery staging is unavailable.",
    )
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

pub struct IdentityAccessService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: IdentityAccessConfiguration,
    clock: Arc<C>,
    control: Option<DatabasePool>,
}

impl<C: Clock + Send + Sync + 'static> IdentityAccessService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: IdentityAccessConfiguration,
        clock: Arc<C>,
        control: DatabasePool,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            control: Some(control),
        }
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.configuration.company()
    }

    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        self.configuration.companies()
    }

    fn access_read() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "iam.read".into(),
            module: Some("identity_access".into()),
            destination: "iam".into(),
            api: true,
        }
    }

    fn access_manage() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "iam.manage".into(),
            module: Some("identity_access".into()),
            destination: "iam".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
        mutation: bool,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let companies = self.configuration.companies.clone();
        move || {
            let mut request = input()?;
            if !companies.contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        }
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<IamAssignmentHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, false),
                Self::access_read(),
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("iam.read")?;
                        let actor = assignment_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgIdentityAssignments::new(connection);
                        let data = assignment_workspace(&mut repository, &actor, now)
                            .await
                            .map_err(business)?;
                        Ok(IamAssignmentHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn revoke<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        assignment_id: String,
        revocation: AssignmentRevocation,
        key: CommandKey,
    ) -> Result<IamAssignmentHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access_manage(),
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let assignment_id = assignment_id.clone();
                    let revocation = revocation.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("iam.manage")?;
                        let actor = assignment_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgIdentityAssignments::new(connection);
                        let data = revoke_assignment(
                            &mut repository,
                            &actor,
                            &key,
                            &assignment_id,
                            &revocation,
                            now,
                        )
                        .await
                        .map_err(business)?;
                        Ok(IamAssignmentHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn people_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: PeopleRelationshipsHttpCommand,
    ) -> Result<PeopleRelationshipsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        let expected = companies.clone();
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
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
                    permission: RELATIONSHIP_MANAGE_PERMISSION.into(),
                    module: Some("people_payroll".into()),
                    destination: "iam".into(),
                    api: true,
                },
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission(RELATIONSHIP_MANAGE_PERMISSION)?;
                        let actor = people_actor(current);
                        let now = clock.now().get();
                        let mut repository = PgPeopleRelationships::new(connection);
                        let data = match command {
                            PeopleRelationshipsHttpCommand::Snapshot => {
                                let scope = snapshot_scope(
                                    current,
                                    actor.company_id.as_str().to_owned(),
                                    actor.assignment_id.as_str().to_owned(),
                                    actor.scope_kind.clone(),
                                    actor.permissions.clone(),
                                    now,
                                );
                                let mut control_connection = control_connection(&control).await?;
                                load_relationships_snapshot(
                                    connection,
                                    &mut control_connection,
                                    &scope,
                                )
                                .await?
                            }
                            PeopleRelationshipsHttpCommand::Preview { change } => {
                                preview_relationship(&mut repository, &actor, change, now).await?
                            }
                            PeopleRelationshipsHttpCommand::Apply {
                                token,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                apply_relationship(&mut repository, &actor, &key, &token, now)
                                    .await?
                            }
                        };
                        Ok(PeopleRelationshipsHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub fn now(&self) -> i64 {
        self.clock.now().get()
    }

    /// Reviewed People access commands. Returns the committed owner response
    /// plus, for an invitation, the Holding review row the composition root
    /// stages into Control *after* this unit commits.
    pub async fn people_grants_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: PeopleGrantsHttpCommand,
    ) -> Result<(PeopleGrantsHttpResponse, Option<DirectInvitationDelivery>), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        let expected = companies.clone();
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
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
                    permission: ACCESS_APPLY_PERMISSION.into(),
                    module: Some("identity_access".into()),
                    destination: "iam".into(),
                    api: true,
                },
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission(ACCESS_APPLY_PERMISSION)?;
                        let actor = grant_actor(current);
                        let now = clock.now().get();
                        let mut repository = PgPeopleGrants::new(connection);
                        let data = match command {
                            PeopleGrantsHttpCommand::Snapshot => {
                                let scope = snapshot_scope(
                                    current,
                                    actor.company_id.clone(),
                                    actor.assignment_id.clone(),
                                    actor.scope_kind.clone(),
                                    actor.permissions.clone(),
                                    now,
                                );
                                let mut control_connection = control_connection(&control).await?;
                                load_access_snapshot(connection, &mut control_connection, &scope)
                                    .await?
                            }
                            PeopleGrantsHttpCommand::Preview { change } => {
                                preview_grant_change(
                                    &mut repository,
                                    &actor,
                                    permission_catalog()?,
                                    change,
                                    now,
                                )
                                .await?
                            }
                            PeopleGrantsHttpCommand::Apply {
                                token,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                apply_grant_change(
                                    &mut repository,
                                    &actor,
                                    permission_catalog()?,
                                    &key,
                                    &token,
                                    now,
                                )
                                .await?
                            }
                        };
                        let delivery = match data["invitationId"].as_str() {
                            Some(invitation_id) => Some(
                                read_direct_invitation(
                                    connection,
                                    holding.as_str(),
                                    current.selection().workspace().company_id.as_str(),
                                    invitation_id,
                                )
                                .await?,
                            ),
                            None => None,
                        };
                        Ok((
                            PeopleGrantsHttpResponse {
                                data,
                                context: context(current),
                            },
                            delivery,
                        ))
                    })
                },
            )
            .await
    }

    /// Reviewed user-management command family. Read/preview/save, the
    /// independent `policy.grant` decision and the native worker reconcile all
    /// run inside the selected serializable Holding unit.
    pub async fn user_management_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: UserManagementHttpCommand,
    ) -> Result<UserManagementHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let expected = companies.clone();
        let mutation = !matches!(command, UserManagementHttpCommand::Read);
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        };
        let access = management_route_access(&command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access,
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        let actor = management_actor(current)?;
                        let now = clock.now().get();
                        let data = match command {
                            UserManagementHttpCommand::Read => {
                                current.require_permission("iam.read")?;
                                management_read(connection, &actor, now).await?
                            }
                            UserManagementHttpCommand::Preview { change } => {
                                management_command(
                                    connection, &actor, change, "", true, None, now,
                                )
                                .await?
                            }
                            UserManagementHttpCommand::Apply {
                                change,
                                token,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                management_command(
                                    connection,
                                    &actor,
                                    change,
                                    key.as_str(),
                                    false,
                                    Some(&token),
                                    now,
                                )
                                .await?
                            }
                            UserManagementHttpCommand::ApplyReview {
                                payload,
                                idempotency_key,
                            } => {
                                CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                apply_management_review(connection, &actor, payload, now).await?
                            }
                            UserManagementHttpCommand::DecideReview {
                                review_id,
                                payload,
                                idempotency_key,
                            } => {
                                CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                decide_management_review(
                                    connection, &actor, &review_id, payload, now,
                                )
                                .await?
                            }
                            UserManagementHttpCommand::Reconcile => {
                                current.require_permission("iam.manage")?;
                                reconcile_management(
                                    connection,
                                    current.selection().workspace().company_id.as_str(),
                                    now,
                                )
                                .await?;
                                serde_json::json!({"companyId": current.selection().workspace().company_id.as_str(), "reconciled": true})
                            }
                        };
                        Ok(UserManagementHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn technology_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: TechnologyHttpCommand,
    ) -> Result<TechnologyHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        let expected = companies.clone();
        let mutation = !matches!(
            command,
            TechnologyHttpCommand::Overview
                | TechnologyHttpCommand::Preview { .. }
                | TechnologyHttpCommand::FieldsPreview { .. }
        );
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        };
        let access = technology_route_access(&command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access,
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        let actor = management_actor(current)?;
                        let now = clock.now().get();
                        let needs_fresh = matches!(
                            command,
                            TechnologyHttpCommand::DirectoryConfigure { .. }
                                | TechnologyHttpCommand::DirectorySubmit { .. }
                                | TechnologyHttpCommand::DirectoryRetry { .. }
                                | TechnologyHttpCommand::Apply { .. }
                                | TechnologyHttpCommand::Retry { .. }
                                | TechnologyHttpCommand::FieldsSync { .. }
                        );
                        let fresh = if needs_fresh {
                            fresh_mfa(
                                control.as_ref(),
                                current.user_id().as_str(),
                                current.session_id().as_str(),
                                now,
                            )
                            .await
                        } else {
                            false
                        };
                        let profile = std::env::var("ERPX_IAM_SECRET_PROFILES")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_default();
                        let connector = PgPositionGpoDirectory::new(profile, ReqwestConnector);
                        let mut data = match command {
                            TechnologyHttpCommand::DirectoryRefresh {
                                input,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                refresh_inventory(
                                    connection,
                                    &actor,
                                    &connector,
                                    &input.connection_id,
                                    input.expected_version,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                            TechnologyHttpCommand::DirectoryConfigure {
                                input,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                configure_automation(
                                    connection,
                                    &actor,
                                    AutomationConfiguration {
                                        connection_id: input.connection_id,
                                        expected_version: input.expected_version,
                                        write_enabled: input.write_enabled,
                                        mappings: input.mappings,
                                    },
                                    key.as_str(),
                                    fresh,
                                    now,
                                )
                                .await?
                            }
                            TechnologyHttpCommand::DirectoryPreview { change, .. } => {
                                preview_change(connection, &actor, change, now).await?
                            }
                            TechnologyHttpCommand::DirectorySubmit {
                                change,
                                token,
                                direct,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                submit_change(
                                    connection,
                                    SubmitChangeInput {
                                        actor: &actor,
                                        input: change,
                                        token: &token,
                                        key: key.as_str(),
                                        direct,
                                        fresh,
                                        now,
                                    },
                                )
                                .await?
                            }
                            TechnologyHttpCommand::DirectoryRetry {
                                input,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                retry_operation(
                                    connection,
                                    &actor,
                                    &input.id,
                                    input.expected_version,
                                    key.as_str(),
                                    fresh,
                                    now,
                                )
                                .await?
                            }
                            TechnologyHttpCommand::DirectoryCancel {
                                input,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                cancel_operation(
                                    connection,
                                    &actor,
                                    &input.id,
                                    input.expected_version,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                            TechnologyHttpCommand::Overview => {
                                technology_overview(connection, &actor, now).await?
                            }
                            TechnologyHttpCommand::Preview { input, .. } => {
                                preview_provisioning(connection, &actor, &input, now).await?
                            }
                            TechnologyHttpCommand::Apply {
                                input,
                                idempotency_key,
                            } => {
                                CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                let person_id = current.command_iam_metadata().person_id.clone();
                                apply_provisioning(
                                    connection,
                                    &actor,
                                    person_id.as_ref().map(|id| id.as_str()),
                                    &input,
                                    fresh,
                                    &|| uuid::Uuid::new_v4().to_string(),
                                    now,
                                )
                                .await?
                            }
                            TechnologyHttpCommand::Retry { input, .. } => {
                                retry_provisioning(connection, &actor, &input, fresh, now).await?
                            }
                            TechnologyHttpCommand::FieldsPreview { input, .. } => {
                                let snapshot_value =
                                    management_read(connection, &actor, now).await?;
                                let snapshot =
                                    FieldSnapshot::from_management_snapshot(&snapshot_value)
                                        .map_err(PgTransactionError::Business)?;
                                preview_mapped_fields(connection, &actor, &input, &snapshot).await?
                            }
                            TechnologyHttpCommand::FieldsSync {
                                input,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                let snapshot_value =
                                    management_read(connection, &actor, now).await?;
                                let snapshot =
                                    FieldSnapshot::from_management_snapshot(&snapshot_value)
                                        .map_err(PgTransactionError::Business)?;
                                let prepared =
                                    load_prepared_field_sync(connection, &actor, &input, &snapshot)
                                        .await?;
                                let effects = FieldSyncConnectionEffects {
                                    connection: std::sync::Mutex::new(Some(connection)),
                                    actor: actor.clone(),
                                    now,
                                    fresh,
                                };
                                sync_from_prepared(
                                    &actor,
                                    &input,
                                    &prepared,
                                    key.as_str(),
                                    &effects,
                                )
                                .await?
                            }
                        };
                        // D3: canonical links only here, never in the shared
                        // directory_operation_command (iam path would
                        // double-wrap via the shim).
                        erpx_work_projection_server::public::work_navigation_http::
                            canonical_destination_links(&mut data);
                        Ok(TechnologyHttpResponse { data })
                    })
                },
            )
            .await
    }

    /// Reviewed Directory automation command family. Objects, work and
    /// mappings run inside the selected serializable Holding unit; provider
    /// effects use the installed connector profile and never select a
    /// connection or grant authority themselves.
    pub async fn technology_evidence_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: TechnologyEvidenceHttpCommand,
    ) -> Result<TechnologyEvidenceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        let expected = companies.clone();
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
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
                    permission: "iam.directory.apply".into(),
                    module: Some("identity_access".into()),
                    destination: "technology".into(),
                    api: true,
                },
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("iam.directory.apply")?;
                        let now = clock.now().get();
                        if !fresh_mfa(
                            control.as_ref(),
                            current.user_id().as_str(),
                            current.session_id().as_str(),
                            now,
                        )
                        .await
                        {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::Forbidden,
                                "FRESH_MFA_REQUIRED",
                                "Verify an authenticator code in My access before this sensitive change.",
                            )));
                        }
                        let files = FilesProvisioningEvidenceFiles::new(
                            current.selection().workspace().company_id.as_str().to_owned(),
                            current.user_id().as_str().to_owned(),
                            now,
                        );
                        let data = match command {
                            TechnologyEvidenceHttpCommand::Bind {
                                operation_id,
                                input,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                bind_provisioning_evidence(
                                    connection,
                                    current.selection().workspace().company_id.as_str(),
                                    &operation_id,
                                    &input,
                                    key.as_str(),
                                    now,
                                    &files,
                                )
                                .await?
                            }
                        };
                        Ok(TechnologyEvidenceHttpResponse { data })
                    })
                },
            )
            .await
    }

    pub async fn directory_operation_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: DirectoryOperationHttpCommand,
    ) -> Result<DirectoryOperationHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        let expected = companies.clone();
        let mutation = !matches!(command, DirectoryOperationHttpCommand::Read);
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        };
        let access = directory_operation_route_access(&command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access,
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        let actor = management_actor(current)?;
                        let now = clock.now().get();
                        let needs_fresh = matches!(
                            command,
                            DirectoryOperationHttpCommand::Configure { .. }
                                | DirectoryOperationHttpCommand::Submit { .. }
                                | DirectoryOperationHttpCommand::Retry { .. }
                        );
                        let fresh = if needs_fresh {
                            fresh_mfa(
                                control.as_ref(),
                                current.user_id().as_str(),
                                current.session_id().as_str(),
                                now,
                            )
                            .await
                        } else {
                            false
                        };
                        let profile = std::env::var("ERPX_IAM_SECRET_PROFILES")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_default();
                        let connector = PgPositionGpoDirectory::new(profile, ReqwestConnector);
                        let data = match command {
                            DirectoryOperationHttpCommand::Read => {
                                current.require_permission("iam.read")?;
                                directory_automation_data(connection, &actor, now).await?
                            }
                            DirectoryOperationHttpCommand::Refresh {
                                connection_id,
                                expected_version,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                refresh_inventory(
                                    connection,
                                    &actor,
                                    &connector,
                                    &connection_id,
                                    expected_version,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                            DirectoryOperationHttpCommand::Configure {
                                input,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                let input: AutomationConfiguration = serde_json::from_value(input)
                                    .map_err(|_| {
                                        PgTransactionError::Business(
                                            erpx_platform_shared_server::public::BusinessError::invalid(
                                                "DIRECTORY_REQUEST_INVALID",
                                                "The directory request is invalid.",
                                            ),
                                        )
                                    })?;
                                configure_automation(
                                    connection,
                                    &actor,
                                    input,
                                    key.as_str(),
                                    fresh,
                                    now,
                                )
                                .await?
                            }
                            DirectoryOperationHttpCommand::Preview { change } => {
                                current.require_permission("iam.directory.manage")?;
                                preview_change(
                                    connection,
                                    &actor,
                                    parse_change(change).map_err(PgTransactionError::Business)?,
                                    now,
                                )
                                .await?
                            }
                            DirectoryOperationHttpCommand::Submit {
                                change,
                                token,
                                direct,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                submit_change(
                                    connection,
                                    SubmitChangeInput {
                                        actor: &actor,
                                        input: parse_change(change)
                                            .map_err(PgTransactionError::Business)?,
                                        token: &token,
                                        key: key.as_str(),
                                        direct,
                                        fresh,
                                        now,
                                    },
                                )
                                .await?
                            }
                            DirectoryOperationHttpCommand::ApplyReview {
                                payload,
                                decision,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                apply_operation_review(
                                    connection,
                                    &actor,
                                    &payload,
                                    &decision,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                            DirectoryOperationHttpCommand::Retry {
                                id,
                                expected_version,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                retry_operation(
                                    connection,
                                    &actor,
                                    &id,
                                    expected_version,
                                    key.as_str(),
                                    fresh,
                                    now,
                                )
                                .await?
                            }
                            DirectoryOperationHttpCommand::Cancel {
                                id,
                                expected_version,
                                idempotency_key,
                            } => {
                                let key = CommandKey::new(idempotency_key)
                                    .map_err(PgTransactionError::Business)?;
                                cancel_operation(
                                    connection,
                                    &actor,
                                    &id,
                                    expected_version,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                        };
                        Ok(DirectoryOperationHttpResponse { data })
                    })
                },
            )
            .await
    }

    pub async fn iam_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: IamRolesReviewsHttpCommand,
    ) -> Result<IamRolesReviewsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let expected = companies.clone();
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "IDENTITY_SCOPE_REQUIRED",
                    "Choose the current authorized Company workspace.",
                ));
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
                    permission: erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::AnyOf(vec![
                        "iam.manage".into(),
                        "iam.roles.manage".into(),
                        "iam.review".into(),
                    ]),
                    module: Some("identity_access".into()),
                    destination: "iam".into(),
                    api: true,
                },
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "IDENTITY_SCOPE_REQUIRED",
                                "Choose the current authorized Company workspace.",
                            )
                            .into());
                        }
                        let actor = iam_role_actor(current)?;
                        let catalog = permission_catalog()?;
                        let now = clock.now().get();
                        let mut repository = PgIamRolesReviews::new(connection);
                        let key = match &command {
                            IamRolesReviewsHttpCommand::SaveRole { idempotency_key, .. }
                            | IamRolesReviewsHttpCommand::DecideReview { idempotency_key, .. }
                            | IamRolesReviewsHttpCommand::StartAccessReview { idempotency_key, .. }
                            | IamRolesReviewsHttpCommand::DecideAccessReviewItem { idempotency_key, .. }
                            | IamRolesReviewsHttpCommand::CancelAccessReview { idempotency_key, .. } => {
                                erpx_platform_shared_server::public::CommandKey::new(idempotency_key.clone())
                                    .map_err(PgTransactionError::Business)?
                            }
                        };
                        let data = match command {
                            IamRolesReviewsHttpCommand::SaveRole { input, .. } => {
                                save_role(&mut repository, &actor, catalog, &key, &input, now)
                                    .await
                            }
                            IamRolesReviewsHttpCommand::DecideReview { review_id, input, .. } => {
                                decide_review(&mut repository, &actor, catalog, &key, &review_id, &input, now)
                                    .await
                            }
                            IamRolesReviewsHttpCommand::StartAccessReview { input, .. } => {
                                start_access_review(&mut repository, &actor, &key, &input, now).await
                            }
                            IamRolesReviewsHttpCommand::DecideAccessReviewItem { item_id, input, .. } => {
                                decide_access_review_item(&mut repository, &actor, &key, &item_id, &input, now)
                                    .await
                            }
                            IamRolesReviewsHttpCommand::CancelAccessReview { campaign_id, input, .. } => {
                                cancel_access_review_campaign(&mut repository, &actor, &key, &campaign_id, &input, now)
                                    .await
                            }
                        }?;
                        Ok(IamRolesReviewsHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// One native Position GPO command. Account session, selected Company,
    /// current Work authority and the serializable Holding transaction stay
    /// here; the owner application and the installed Directory connector own
    /// the mapping rules and effects.
    pub async fn position_gpo_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: PositionGpoHttpCommand,
    ) -> Result<PositionGpoHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        let write = matches!(
            &command,
            PositionGpoHttpCommand::Publish { .. }
                | PositionGpoHttpCommand::Unmap { .. }
                | PositionGpoHttpCommand::Retry { .. }
                | PositionGpoHttpCommand::RetryConfig { .. }
                | PositionGpoHttpCommand::NotRequired { .. }
        );
        let expected = companies.clone();
        let input = move || {
            let mut request = input()?;
            if !expected.contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = write;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![
                        "iam.read".into(),
                        "people.read".into(),
                        "people.manage".into(),
                        "organization.manage".into(),
                        "iam.directory.apply".into(),
                    ]),
                    module: Some("identity_access".into()),
                    destination: "technology".into(),
                    api: true,
                },
                IdentityAccessSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        let actor = iam_role_actor(current)?;
                        let now = clock.now().get();
                        let fresh = if write {
                            fresh_mfa(
                                control.as_ref(),
                                current.user_id().as_str(),
                                current.session_id().as_str(),
                                now,
                            )
                            .await
                        } else {
                            false
                        };
                        let key = match &command {
                            PositionGpoHttpCommand::Publish {
                                idempotency_key, ..
                            }
                            | PositionGpoHttpCommand::Unmap {
                                idempotency_key, ..
                            }
                            | PositionGpoHttpCommand::Retry {
                                idempotency_key, ..
                            }
                            | PositionGpoHttpCommand::RetryConfig {
                                idempotency_key, ..
                            }
                            | PositionGpoHttpCommand::NotRequired {
                                idempotency_key, ..
                            } => Some(
                                CommandKey::new(idempotency_key.clone())
                                    .map_err(PgTransactionError::Business)?,
                            ),
                            _ => None,
                        };
                        let key = key.as_ref().map(CommandKey::as_str).unwrap_or_default();
                        let profile = std::env::var("ERPX_IAM_SECRET_PROFILES")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_default();
                        let mut directory = PgPositionGpoDirectory::new(profile, ReqwestConnector);
                        let mut repository = PgPositionGpo::new(connection);
                        let data = match command {
                            // Intercepted in `execute` before the cookie
                            // authorizer; reaching it here means a caller
                            // misrouted the system read onto the browser path.
                            PositionGpoHttpCommand::SystemOverview { .. } => Err(scope().into()),
                            PositionGpoHttpCommand::Overview => {
                                position_gpo_overview(&mut repository, &actor, now).await
                            }
                            PositionGpoHttpCommand::Preview { input } => preview_position_gpo(
                                &mut repository,
                                &mut directory,
                                &actor,
                                &input,
                                now,
                            )
                            .await
                            .map(|preview| preview.value),
                            PositionGpoHttpCommand::Publish { input, .. } => {
                                publish_position_gpo(
                                    &mut repository,
                                    &mut directory,
                                    &actor,
                                    FreshMfa(fresh),
                                    key,
                                    &input,
                                    now,
                                )
                                .await
                            }
                            PositionGpoHttpCommand::UnmapPreview { input } => {
                                preview_unmap_position_gpo(&mut repository, &actor, &input, now)
                                    .await
                            }
                            PositionGpoHttpCommand::Unmap { input, .. } => {
                                unmap_position_gpo(
                                    &mut repository,
                                    &actor,
                                    FreshMfa(fresh),
                                    key,
                                    &input,
                                    now,
                                )
                                .await
                            }
                            PositionGpoHttpCommand::Retry { input, .. } => {
                                retry_position_gpo(
                                    &mut repository,
                                    &actor,
                                    FreshMfa(fresh),
                                    key,
                                    &input,
                                    now,
                                )
                                .await
                            }
                            PositionGpoHttpCommand::RetryConfig { input, .. } => {
                                retry_position_gpo_config(
                                    &mut repository,
                                    &actor,
                                    FreshMfa(fresh),
                                    key,
                                    &input,
                                    now,
                                )
                                .await
                            }
                            PositionGpoHttpCommand::NotRequired { input, .. } => {
                                mark_position_gpo_not_required(
                                    &mut repository,
                                    &actor,
                                    key,
                                    &input,
                                    now,
                                )
                                .await
                            }
                        }?;
                        Ok(PositionGpoHttpResponse { data })
                    })
                },
            )
            .await
    }
}

/// Fresh-MFA is a Control-store fact for the same session. A missing Control
/// pool or a failed read is reported as not fresh, never as success.
async fn fresh_mfa(
    control: Option<&DatabasePool>,
    user_id: &str,
    session_id: &str,
    now: i64,
) -> bool {
    let Some(control) = control else {
        return false;
    };
    let Ok(mut connection) = control.raw().acquire().await else {
        return false;
    };
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM iam_mfa_sessions f \
         JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled=true \
         JOIN session s ON s.id=f.session_id AND s.\"userId\"=f.user_id \
         WHERE f.user_id=$1 AND f.session_id=$2 AND f.verified_at>$3 \
         AND s.\"expiresAt\"::timestamptz>to_timestamp($4::double precision/1000.0))",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(now - MFA_FRESH_MS)
    .bind(now as f64)
    .fetch_one(&mut *connection)
    .await
    .unwrap_or(false)
}

pub struct IdentityAccessBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<IdentityAccessService<C>>,
    control: Option<DatabasePool>,
    holding_database: Option<DatabasePool>,
    system_fixture_fallback: bool,
}

impl<C: Clock + Send + Sync + 'static> IdentityAccessBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<IdentityAccessService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            control: None,
            holding_database: None,
            system_fixture_fallback: false,
        }
    }

    /// Supply the committed Control and Holding pools for the post-commit
    /// direct-invitation delivery staging. Without them an invitation commits
    /// the review but fails closed before any Control delivery row is written.
    pub fn with_delivery_databases(mut self, control: DatabasePool, holding: DatabasePool) -> Self {
        self.control = Some(control);
        self.holding_database = Some(holding);
        self
    }

    /// Supply the Holding pool for the loopback Company-keyed system overview
    /// read. Without it the system route fails closed unavailable.
    pub fn with_holding_pool(mut self, holding: DatabasePool) -> Self {
        self.holding_database = Some(holding);
        self
    }

    /// Test-profile fixture companies are leased under ids the PDA
    /// config never registers, so the exact registered-Company check
    /// answers scope errors for every suite read. With this flag the
    /// loopback boundary plus the matching path/header Company remain
    /// the proof (pp company-route default precedent).
    pub fn with_system_fixture_fallback(mut self, fallback: bool) -> Self {
        self.system_fixture_fallback = fallback;
        self
    }

    /// System overview read for programmatic callers (workers/tests) that
    /// hold the already-authorized actor's Company but no browser cookie.
    /// Proof is the loopback boundary plus this exact registered Company
    /// target and the matching `x-erpx-context-company` header (the N394
    /// system-notification pattern); no DeviceProof is minted and the write
    /// commands stay on the cookie route above. `canManage` is false.
    async fn system_overview(
        &self,
        company_id: &str,
        headers: &HeaderMap,
    ) -> Result<PositionGpoHttpResponse, Error> {
        if !self.system_fixture_fallback
            && !self
                .service
                .companies()
                .iter()
                .any(|company| company.as_str() == company_id)
        {
            return Err(scope().into());
        }
        let header_company = unique_request_header(headers, "x-erpx-context-company")
            .map_err(PgTransactionError::Business)?;
        if header_company != Some(company_id) {
            return Err(scope().into());
        }
        let pool = self
            .holding_database
            .clone()
            .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
        let company = company_id.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    let mut repository = PgPositionGpo::new(connection);
                    let mut data = repository.overview(&company, None, None).await?;
                    if let Some(object) = data.as_object_mut() {
                        object.insert("canManage".into(), Value::Bool(false));
                    }
                    Ok(PositionGpoHttpResponse { data })
                })
            })
            .await
    }

    async fn stage_direct_invitation(
        &self,
        delivery: DirectInvitationDelivery,
    ) -> Result<(), Error> {
        let (Some(control), Some(holding)) = (&self.control, &self.holding_database) else {
            return Err(PgTransactionError::Business(delivery_unavailable()));
        };
        let secret = std::env::var("BETTER_AUTH_SECRET")
            .ok()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| PgTransactionError::Business(delivery_unavailable()))?;
        let token_hash = direct_invitation_token_hash(&secret, &delivery.invitation_id);
        let mut control = control
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(delivery_unavailable()))?;
        let mut holding = holding
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(delivery_unavailable()))?;
        stage_direct_invitation_delivery(
            &mut control,
            &mut holding,
            &delivery,
            &token_hash,
            self.service.now(),
        )
        .await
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
                company_id: context_company(self.service.companies(), headers)?,
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    fn expected(headers: &HeaderMap) -> Result<ExpectedWorkSelection, BusinessError> {
        Ok(ExpectedWorkSelection {
            revision: unique_request_header(headers, "x-erpx-context-revision")?
                .ok_or_else(changed)?
                .parse()
                .map_err(|_| changed())?,
            assignment_id: AssignmentId::new(
                unique_request_header(headers, "x-erpx-context-assignment")
                    .map_err(|_| changed())?
                    .ok_or_else(changed)?,
            )
            .map_err(|_| changed())?,
            assignment_version: unique_request_header(
                headers,
                "x-erpx-context-assignment-version",
            )?
            .ok_or_else(changed)?
            .parse()
            .map_err(|_| changed())?,
        })
    }
}

impl<C: Clock + Send + Sync + 'static> UserManagementHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: UserManagementHttpRequest<'a>,
    ) -> UserManagementHttpFuture<'a, UserManagementHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            if !matches!(&request.command, UserManagementHttpCommand::Read) {
                selection.expected = Some(Self::expected(request.headers)?);
            }
            self.service
                .user_management_command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> TechnologyHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: TechnologyHttpRequest<'a>,
    ) -> TechnologyHttpFuture<'a, TechnologyHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            if !matches!(
                &request.command,
                TechnologyHttpCommand::Overview
                    | TechnologyHttpCommand::Preview { .. }
                    | TechnologyHttpCommand::FieldsPreview { .. }
            ) {
                selection.expected = Some(Self::expected(request.headers)?);
            }
            self.service
                .technology_command(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> TechnologyEvidenceHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: TechnologyEvidenceHttpRequest<'a>,
    ) -> TechnologyEvidenceHttpFuture<'a, TechnologyEvidenceHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.expected = Some(Self::expected(request.headers)?);
            self.service
                .technology_evidence_command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> DirectoryOperationHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: DirectoryOperationHttpRequest<'a>,
    ) -> DirectoryOperationHttpFuture<'a, DirectoryOperationHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            if !matches!(&request.command, DirectoryOperationHttpCommand::Read) {
                selection.expected = Some(Self::expected(request.headers)?);
            }
            self.service
                .directory_operation_command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> IamRolesReviewsHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: IamRolesReviewsHttpRequest<'a>,
    ) -> IamRolesReviewsHttpFuture<'a, IamRolesReviewsHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.expected = Some(Self::expected(request.headers)?);
            self.service
                .iam_command(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PeopleRelationshipsHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: PeopleRelationshipsHttpRequest<'a>,
    ) -> PeopleRelationshipsHttpFuture<'a, PeopleRelationshipsHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.expected = Some(Self::expected(request.headers)?);
            self.service
                .people_command(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PeopleGrantsHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: PeopleGrantsHttpRequest<'a>,
    ) -> PeopleGrantsHttpFuture<'a, PeopleGrantsHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.expected = Some(Self::expected(request.headers)?);
            let (reply, delivery) = self
                .service
                .people_grants_command(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)?;
            // The Holding unit has committed. Staging only queues Control rows:
            // a failure here must never roll back the assignment or invitation.
            if let Some(delivery) = delivery {
                self.stage_direct_invitation(delivery)
                    .await
                    .map_err(business)?;
            }
            Ok(reply)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> IamAssignmentHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: IamAssignmentHttpRequest<'a>,
    ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            match request.command {
                IamAssignmentHttpCommand::Workspace => self
                    .service
                    .workspace(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business),
                IamAssignmentHttpCommand::Revoke {
                    assignment_id,
                    input,
                    idempotency_key,
                } => {
                    selection.expected = Some(Self::expected(request.headers)?);
                    let key = CommandKey::new(idempotency_key)?;
                    self.service
                        .revoke(
                            request.host,
                            proof,
                            move || Ok(selection),
                            assignment_id,
                            input,
                            key,
                        )
                        .await
                        .map_err(business)
                }
            }
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PositionGpoHttpBackend for IdentityAccessBackend<C> {
    fn execute<'a>(
        &'a self,
        request: PositionGpoHttpRequest<'a>,
    ) -> PositionGpoHttpFuture<'a, PositionGpoHttpResponse> {
        Box::pin(async move {
            if let PositionGpoHttpCommand::SystemOverview { company_id } = &request.command {
                let company_id = company_id.clone();
                return self
                    .system_overview(&company_id, request.headers)
                    .await
                    .map_err(business);
            }
            let (proof, mut selection) = self.context(request.headers)?;
            if matches!(
                &request.command,
                PositionGpoHttpCommand::Publish { .. }
                    | PositionGpoHttpCommand::Unmap { .. }
                    | PositionGpoHttpCommand::Retry { .. }
                    | PositionGpoHttpCommand::RetryConfig { .. }
                    | PositionGpoHttpCommand::NotRequired { .. }
            ) {
                selection.expected = Some(Self::expected(request.headers)?);
            }
            self.service
                .position_gpo_command(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<IamAssignmentHttpTarget>) -> Result<axum::Router, BusinessError> {
    erpx_identity_access_server::public::assignment_http::iam_assignment_http_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;
    use erpx_platform_shared_server::public::TimestampMillis;

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(0)
        }
    }

    fn stamped(revision: Option<&str>, assignment: Option<&str>, version: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-revision", revision),
            ("x-erpx-context-assignment", assignment),
            ("x-erpx-context-assignment-version", version),
        ] {
            if let Some(value) = value {
                headers.insert(name, HeaderValue::from_str(value).unwrap());
            }
        }
        headers
    }

    #[test]
    fn expected_captures_the_current_selection_stamps() {
        let headers = stamped(Some("7"), Some("grant-a"), Some("3"));
        let expected = IdentityAccessBackend::<FixedClock>::expected(&headers).unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_id, AssignmentId::new("grant-a").unwrap());
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn expected_rejects_missing_or_invalid_stamps_as_changed() {
        for headers in [
            stamped(None, Some("grant-a"), Some("3")),
            stamped(Some("7"), None, Some("3")),
            stamped(Some("7"), Some("grant-a"), None),
            stamped(Some("seven"), Some("grant-a"), Some("3")),
            stamped(Some("7"), Some("grant-a"), Some("three")),
        ] {
            let error = IdentityAccessBackend::<FixedClock>::expected(&headers).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    fn company_headers(value: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(value) = value {
            headers.insert(
                "x-erpx-context-company",
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn context_company_single_company_pins_without_selector() {
        let companies = BTreeSet::from([CompanyId::new("co-1").unwrap()]);
        assert_eq!(
            context_company(&companies, &company_headers(None)).unwrap(),
            CompanyId::new("co-1").unwrap()
        );
        assert_eq!(
            context_company(&companies, &company_headers(Some("co-1"))).unwrap(),
            CompanyId::new("co-1").unwrap()
        );
    }

    #[test]
    fn context_company_multi_company_requires_registered_header() {
        let companies = BTreeSet::from([
            CompanyId::new("co-1").unwrap(),
            CompanyId::new("co-2").unwrap(),
        ]);
        assert_eq!(
            context_company(&companies, &company_headers(Some("co-2"))).unwrap(),
            CompanyId::new("co-2").unwrap()
        );
        for value in [None, Some("co-9"), Some("")] {
            let error = context_company(&companies, &company_headers(value)).unwrap_err();
            assert_eq!(error.code, "IDENTITY_ACCESS_SCOPE_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
        let mut duplicate = company_headers(Some("co-1"));
        duplicate.append(
            "x-erpx-context-company",
            HeaderValue::from_str("co-2").unwrap(),
        );
        assert!(context_company(&companies, &duplicate).is_err());
    }

    #[test]
    fn context_company_rejects_empty_set() {
        let error =
            context_company(&BTreeSet::new(), &company_headers(Some("co-1"))).unwrap_err();
        assert_eq!(error.code, "IDENTITY_ACCESS_SCOPE_REQUIRED");
    }

    #[test]
    fn iam_surface_requirements_use_the_catalogue_module() {
        let directory = directory_operation_route_access(&DirectoryOperationHttpCommand::Read);
        assert_eq!(directory.module.as_deref(), Some("identity_access"));
        let technology = technology_route_access(&TechnologyHttpCommand::Overview);
        assert_eq!(technology.module.as_deref(), Some("identity_access"));
        let management = management_route_access(&UserManagementHttpCommand::Read);
        assert_eq!(management.module.as_deref(), Some("identity_access"));
        assert_eq!(
            IdentityAccessService::<FixedClock>::access_read()
                .module
                .as_deref(),
            Some("identity_access")
        );
        assert_eq!(
            IdentityAccessService::<FixedClock>::access_manage()
                .module
                .as_deref(),
            Some("identity_access")
        );
    }

    #[test]
    fn no_requirement_in_this_file_uses_the_legacy_iam_module() {
        let source = include_str!("identity_access.rs");
        let legacy = concat!("Some(\"iam", "\".into())");
        assert!(!source.contains(legacy));
        let catalogue = concat!("Some(\"identity", "_access\".into())");
        assert!(source.contains(catalogue));
    }
}
