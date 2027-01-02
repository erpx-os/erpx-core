//! Native Customer Authority customer-access assembly. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! customer access workspace, detail, request and change facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_customer_authority_server::public::access::PgCustomerAccess;
use erpx_customer_authority_server::public::access::{
    AccessAction, AccessActor, AccessChange, AccessRequest, access_detail, access_workspace,
    binding_not_found, change_access, request_access,
};
use erpx_customer_authority_server::public::access_sources::{
    AccessSourceRow, AccessSourcesBackend, AccessSourcesQuery, AccessSourcesRequest,
    PgAccessSources, SourcesFuture, customer_access_sources,
};
use erpx_customer_authority_server::public::sales_review_counts::{
    PgSalesReviewCounts, ReviewCount, ReviewCountsFuture, SalesReviewCountsBackend,
    SalesReviewCountsQuery, SalesReviewCountsRequest, sales_customer_review_counts,
};
use erpx_customer_authority_server::public::access_http::{
    CustomerAccessHttpBackend, CustomerAccessHttpCommand, CustomerAccessHttpFuture,
    CustomerAccessHttpRequest, CustomerAccessHttpResponse, CustomerAccessHttpTarget,
    CustomerAccessReadRequest,
};
use erpx_customer_authority_server::public::duplicates::{
    DuplicateChange, DuplicateReviewRequest, PgCustomerDuplicateReview, change_duplicate_review,
    duplicate_review_detail, duplicate_review_workspace, request_duplicate_review,
};
use erpx_customer_authority_server::public::duplicates_http::{
    CustomerDuplicateHttpBackend, CustomerDuplicateHttpCommand, CustomerDuplicateHttpFuture,
    CustomerDuplicateHttpRequest, CustomerDuplicateHttpResponse,
};
use erpx_customer_authority_server::public::identity::{
    IdentityChange, IdentityRequest, PgCustomerIdentity, change_customer_identity, identity_detail,
    identity_workspace, request_customer_identity_change,
};
use erpx_customer_authority_server::public::identity_http::{
    CustomerIdentityHttpBackend, CustomerIdentityHttpCommand, CustomerIdentityHttpFuture,
    CustomerIdentityHttpRequest, CustomerIdentityHttpResponse,
};
use erpx_customer_authority_server::public::portal_invitations::{
    InvitationAction, InvitationCommand, PgPortalInvitation, invitation_history, issue_invitation,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_customer_authority_server::public::customer_authority_wave3::{
    CustomerAuthorityWave3Command, CustomerAuthorityWave3ExecuteFuture,
    CustomerAuthorityWave3Future, execute_customer_authority_wave3, plan_customer_authority_wave3,
};
use erpx_customer_authority_server::public::read_execute::{
    PgCustomerAuthorityReadExecute, is_execute_kind,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_AUTHORITY_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn require_company(configured: &CompanyId, selected: &CompanyId) -> Result<(), BusinessError> {
    if configured != selected {
        return Err(scope());
    }
    Ok(())
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_UNAVAILABLE",
        "The Customer Authority workspace is unavailable.",
    )
}

fn invalid_request() -> BusinessError {
    erpx_customer_authority_server::public::access::request_invalid()
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct CustomerAuthoritySources;

impl HoldingWorkSourcePreparation for CustomerAuthoritySources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct CustomerAuthorityConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl CustomerAuthorityConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn access_actor(current: &AuthorizedWorkContext) -> Result<AccessActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(AccessActor {
        user_id: current.user_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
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

pub struct CustomerAuthorityService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CustomerAuthorityConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CustomerAuthorityService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CustomerAuthorityConfiguration,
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
            permission: "commerce.read".into(),
            module: Some("customer_authority".into()),
            destination: "customer_authority".into(),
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
            require_company(&company, &request.company_id)?;
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<CustomerAccessHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.workspace_inner(host, proof, input, true).await
    }

    async fn workspace_inner<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        enforce_package: bool,
    ) -> Result<CustomerAccessHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let enforce_package = enforce_package;
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let now = clock.now();
                        let now_ms = now.get();
                        let mut repository = PgCustomerAccess::new(connection);
                        let mut data = access_workspace(&mut repository, &actor, now_ms).await?;
                        let mode = if enforce_package {
                            public_detail_package_mode()?
                        } else {
                            PackageEnforcementMode::Disabled
                        };
                        if mode != PackageEnforcementMode::Disabled {
                            require_public_detail_release(connection, &company).await?;
                            let catalogue = current_package_catalogue()?;
                            let access = PgCapabilityDecisionReader::new(
                                company.clone(), connection, &catalogue,
                            )
                            .access("sales.portal", mode, now)
                            .await?;
                            if !access.history {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    access.codes.history.as_code(),
                                    "This package does not permit the requested work.",
                                ).into());
                            }
                            let object = data.as_object_mut().ok_or_else(unavailable)?;
                            if let Some(rows) = object.get_mut("rows").and_then(Value::as_array_mut) {
                                for row in rows {
                                    let Some(row) = row.as_object_mut() else { continue };
                                    let can_review = row.get("canReview").and_then(Value::as_bool).unwrap_or(false);
                                    let can_revoke = row.get("canRevoke").and_then(Value::as_bool).unwrap_or(false);
                                    row.insert("canReview".into(), Value::Bool(can_review && access.new_work));
                                    row.insert("canReject".into(), Value::Bool(can_review && access.settle_existing));
                                    row.insert("canRevoke".into(), Value::Bool(can_revoke && access.settle_existing));
                                }
                            }
                            if !access.new_work {
                                object.insert("sources".into(), Value::Array(Vec::new()));
                            }
                            object.insert("purchase".into(), serde_json::json!({
                                "newWork": access.new_work,
                                "settleExisting": access.settle_existing,
                                "history": access.history,
                                "revision": access.revision,
                            }));
                        }
                        Ok(CustomerAccessHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Native sales customer-review counts for the current Company scope.
    pub async fn sales_review_counts<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<Vec<ReviewCount>, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(),
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let workspace = current.selection().workspace();
                        let query = SalesReviewCountsQuery {
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                        };
                        let mut source = PgSalesReviewCounts::new(connection);
                        sales_customer_review_counts(&mut source, query)
                            .await
                            .map_err(Into::into)
                    })
                },
            )
            .await
    }

    /// Native approved customer-access document list for the current Company scope.
    pub async fn access_sources<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<Vec<AccessSourceRow>, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let workspace = current.selection().workspace();
                        let query = AccessSourcesQuery {
                            company_id: company.as_str().to_owned(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                        };
                        let mut source = PgAccessSources::new(connection);
                        customer_access_sources(&mut source, query)
                            .await
                            .map_err(Into::into)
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
    ) -> Result<CustomerAccessHttpResponse, Error>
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
                CustomerAuthoritySources,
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
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerAccess::new(connection);
                        let data = access_detail(&mut repository, &actor, &id, now).await?;
                        Ok(CustomerAccessHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Browser detail and invitations share the selected Holding snapshot.
    pub async fn public_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<CustomerAccessHttpResponse, Error>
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
                CustomerAuthoritySources,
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
                        let actor = access_actor(current)?;
                        let now = clock.now();
                        actor.require_read(now.get())?;
                        actor.require_sales(now.get())?;
                        let mode = public_detail_package_mode()?;
                        let purchase = if mode == PackageEnforcementMode::Disabled {
                            None
                        } else {
                            require_public_detail_release(connection, &company).await?;
                            if !PgCustomerAccess::new(connection)
                                .purchase_source_visible(&actor, &id)
                                .await?
                            {
                                return Err(binding_not_found().into());
                            }
                            let catalogue = current_package_catalogue()?;
                            let access = PgCapabilityDecisionReader::new(company, connection, &catalogue)
                                .access("sales.portal", mode, now)
                                .await?;
                            if !access.history {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    access.codes.history.as_code(),
                                    "This package does not permit the requested work.",
                                ).into());
                            }
                            Some(serde_json::json!({
                                "newWork": access.new_work,
                                "settleExisting": access.settle_existing,
                                "history": access.history,
                                "revision": access.revision,
                            }))
                        };
                        let mut data = access_detail(
                            &mut PgCustomerAccess::new(connection), &actor, &id, now.get(),
                        ).await?;
                        // The invitation repository accepts an id only. Its
                        // query is reached after the scoped binding is proven.
                        let history = invitation_history(&mut PgPortalInvitation::new(connection), &id).await?;
                        let object = data.as_object_mut().ok_or_else(unavailable)?;
                        object.insert("invitations".into(), Value::Array(history.invitations));
                        object.insert("invitationEvents".into(), Value::Array(history.invitation_events));
                        if let Some(purchase) = purchase {
                            object.insert("purchase".into(), purchase);
                        }
                        erpx_work_projection_server::public::work_navigation_http::canonical_destination_links(&mut data);
                        Ok(CustomerAccessHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn request<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command_input: AccessRequest,
        idempotency_key: String,
    ) -> Result<CustomerAccessHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let key = CommandKey::new(idempotency_key)
                            .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerAccess::new(connection);
                        let data =
                            request_access(&mut repository, &actor, &key, &command_input, now)
                                .await?;
                        Ok(CustomerAccessHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn change<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        binding_id: String,
        command_input: AccessChange,
        idempotency_key: String,
    ) -> Result<CustomerAccessHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let binding_id = binding_id.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let key = CommandKey::new(idempotency_key)
                            .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerAccess::new(connection);
                        let data = change_access(
                            &mut repository,
                            &actor,
                            &key,
                            &binding_id,
                            &command_input,
                            now,
                        )
                        .await?;
                        Ok(CustomerAccessHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn duplicates_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<CustomerDuplicateHttpResponse, Error>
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
                CustomerAuthoritySources,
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
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerDuplicateReview::new(connection);
                        let data = duplicate_review_workspace(&mut repository, &actor, now).await?;
                        Ok(CustomerDuplicateHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn duplicates_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        review_id: String,
    ) -> Result<CustomerDuplicateHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let review_id = review_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerDuplicateReview::new(connection);
                        let data =
                            duplicate_review_detail(&mut repository, &actor, &review_id, now)
                                .await?;
                        Ok(CustomerDuplicateHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn duplicates_request<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command_input: DuplicateReviewRequest,
        idempotency_key: String,
    ) -> Result<CustomerDuplicateHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let key = CommandKey::new(idempotency_key)
                            .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerDuplicateReview::new(connection);
                        let data = request_duplicate_review(
                            &mut repository,
                            &actor,
                            &key,
                            &command_input,
                            now,
                        )
                        .await?;
                        Ok(CustomerDuplicateHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn duplicates_change<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        review_id: String,
        command_input: DuplicateChange,
        idempotency_key: String,
    ) -> Result<CustomerDuplicateHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let review_id = review_id.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let key = CommandKey::new(idempotency_key)
                            .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerDuplicateReview::new(connection);
                        let data = change_duplicate_review(
                            &mut repository,
                            &actor,
                            &key,
                            &review_id,
                            &command_input,
                            now,
                        )
                        .await?;
                        Ok(CustomerDuplicateHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn identity_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<CustomerIdentityHttpResponse, Error>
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
                CustomerAuthoritySources,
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
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerIdentity::new(connection);
                        let data = identity_workspace(&mut repository, &actor, now).await?;
                        Ok(CustomerIdentityHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn identity_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        change_id: String,
    ) -> Result<CustomerIdentityHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let change_id = change_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerIdentity::new(connection);
                        let data =
                            identity_detail(&mut repository, &actor, &change_id, now).await?;
                        Ok(CustomerIdentityHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn identity_request<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command_input: IdentityRequest,
        idempotency_key: String,
    ) -> Result<CustomerIdentityHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let key = CommandKey::new(idempotency_key)
                            .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerIdentity::new(connection);
                        let data = request_customer_identity_change(
                            &mut repository,
                            &actor,
                            &key,
                            &command_input,
                            now,
                        )
                        .await?;
                        Ok(CustomerIdentityHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn identity_change<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        change_id: String,
        command_input: IdentityChange,
        idempotency_key: String,
    ) -> Result<CustomerIdentityHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let change_id = change_id.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let key = CommandKey::new(idempotency_key)
                            .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let mut repository = PgCustomerIdentity::new(connection);
                        let data = change_customer_identity(
                            &mut repository,
                            &actor,
                            &key,
                            &change_id,
                            &command_input,
                            now,
                        )
                        .await?;
                        Ok(CustomerIdentityHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

#[derive(Clone, Default)]
pub struct CustomerAuthorityReadExecutor {
    pool: Option<DatabasePool>,
}

impl CustomerAuthorityReadExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool: Some(pool) }
    }

    async fn execute(
        &self,
        kind: &str,
        values: &[Value],
    ) -> Result<Option<Value>, BusinessError> {
        let Some(pool) = &self.pool else {
            return Ok(None);
        };
        if !is_execute_kind(kind) {
            return Ok(None);
        }
        let kind = kind.to_owned();
        let values = values.to_vec();
        PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |connection| {
                let kind = kind.clone();
                let values = values.clone();
                Box::pin(async move {
                    PgCustomerAuthorityReadExecute::new(connection)
                        .execute_read(&kind, &values)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map(|rows| Some(Value::Array(rows)))
            .map_err(business)
    }
}

pub struct CustomerAuthorityBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CustomerAuthorityService<C>>,
    read_executor: CustomerAuthorityReadExecutor,
}

impl<C: Clock + Send + Sync + 'static> CustomerAuthorityBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CustomerAuthorityService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            read_executor: CustomerAuthorityReadExecutor::default(),
        }
    }

    pub fn with_read_pool(mut self, pool: DatabasePool) -> Self {
        self.read_executor = CustomerAuthorityReadExecutor::new(pool);
        self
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

fn duplicate_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Provide a complete duplicate review request.",
    )
}

impl<C: Clock + Send + Sync + 'static> CustomerDuplicateHttpBackend
    for CustomerAuthorityBackend<C>
{
    fn execute<'a>(
        &'a self,
        request: CustomerDuplicateHttpRequest<'a>,
    ) -> CustomerDuplicateHttpFuture<'a, CustomerDuplicateHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match request.command {
                CustomerDuplicateHttpCommand::Workspace => self
                    .service
                    .duplicates_workspace(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business),
                CustomerDuplicateHttpCommand::Detail { review_id } => self
                    .service
                    .duplicates_detail(request.host, proof, move || Ok(selection), review_id)
                    .await
                    .map_err(business),
                CustomerDuplicateHttpCommand::Request {
                    body,
                    idempotency_key,
                } => {
                    let command_input: DuplicateReviewRequest =
                        serde_json::from_value(body).map_err(|_| duplicate_invalid())?;
                    self.service
                        .duplicates_request(
                            request.host,
                            proof,
                            move || Ok(selection),
                            command_input,
                            idempotency_key,
                        )
                        .await
                        .map_err(business)
                }
                CustomerDuplicateHttpCommand::Change {
                    review_id,
                    mut body,
                    idempotency_key,
                } => {
                    if let Some(object) = body.as_object_mut() {
                        object.remove("id");
                    }
                    let command_input: DuplicateChange =
                        serde_json::from_value(body).map_err(|_| duplicate_invalid())?;
                    self.service
                        .duplicates_change(
                            request.host,
                            proof,
                            move || Ok(selection),
                            review_id,
                            command_input,
                            idempotency_key,
                        )
                        .await
                        .map_err(business)
                }
            }
        })
    }
}

fn identity_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Provide a complete customer identity request.",
    )
}

impl<C: Clock + Send + Sync + 'static> CustomerIdentityHttpBackend for CustomerAuthorityBackend<C> {
    fn execute<'a>(
        &'a self,
        request: CustomerIdentityHttpRequest<'a>,
    ) -> CustomerIdentityHttpFuture<'a, CustomerIdentityHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match request.command {
                CustomerIdentityHttpCommand::Workspace => self
                    .service
                    .identity_workspace(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business),
                CustomerIdentityHttpCommand::Detail { change_id } => self
                    .service
                    .identity_detail(request.host, proof, move || Ok(selection), change_id)
                    .await
                    .map_err(business),
                CustomerIdentityHttpCommand::Request {
                    body,
                    idempotency_key,
                } => {
                    let command_input: IdentityRequest =
                        serde_json::from_value(body).map_err(|_| identity_invalid())?;
                    self.service
                        .identity_request(
                            request.host,
                            proof,
                            move || Ok(selection),
                            command_input,
                            idempotency_key,
                        )
                        .await
                        .map_err(business)
                }
                CustomerIdentityHttpCommand::Change {
                    change_id,
                    mut body,
                    idempotency_key,
                } => {
                    if let Some(object) = body.as_object_mut() {
                        object.remove("id");
                    }
                    let command_input: IdentityChange =
                        serde_json::from_value(body).map_err(|_| identity_invalid())?;
                    self.service
                        .identity_change(
                            request.host,
                            proof,
                            move || Ok(selection),
                            change_id,
                            command_input,
                            idempotency_key,
                        )
                        .await
                        .map_err(business)
                }
            }
        })
    }
}

fn package_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    match std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned())
        .as_str()
    {
        "disabled" => Ok(PackageEnforcementMode::Disabled),
        "shadow" => Ok(PackageEnforcementMode::Shadow),
        "enforced" => {
            if std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local") {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                    "Package enforcement is unavailable in this environment.",
                ));
            }
            Ok(PackageEnforcementMode::Enforced)
        }
        _ => Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_CONFIGURATION",
            "Package enforcement is unavailable.",
        )),
    }
}

fn public_detail_package_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = package_enforcement_mode()?;
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

async fn require_public_detail_release(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<(), Error> {
    if std::env::var("NODE_ENV").ok().as_deref() != Some("production")
        || engineering_detail_release(connection, company).await?
    {
        return Ok(());
    }
    Err(BusinessError::new(
        FailureKind::Forbidden,
        "FEATURE_COMING_SOON",
        "Customer access is not released for this Company.",
    ).into())
}

#[cfg(unix)]
async fn engineering_detail_release(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<bool, Error> {
    use erpx_platform_administration_server::public::{
        legal_release::EngineeringReadConfiguration,
        native_engineering_database_identity::inspect_native_engineering_identity,
        native_engineering_verification_read::{
            ActiveVerificationQuery, PgEngineeringVerificationRead, read_active,
        },
        native_roster_snapshot::capture_attested_native_roster_snapshot,
    };
    let Some(run) = std::env::var("ERPX_ENGINEERING_VERIFICATION_RUN").ok() else {
        return Ok(false);
    };
    let configuration = EngineeringReadConfiguration {
        run,
        environment: std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
        port: std::env::var("PORT").unwrap_or_default(),
        browser_simulation_port: std::env::var("ERPX_BROWSER_SIMULATION_PORT").unwrap_or_default(),
        data_directory: std::env::var_os("ERPX_DATA_DIR").unwrap_or_default().into(),
    };
    let artifact = crate::finance_production_release::current_software_version();
    const MAX_ATTESTATION_BYTES: usize = 16 * 1024 * 1024;
    let Some((attestation, roster)) =
        capture_attested_native_roster_snapshot(&configuration, &artifact, MAX_ATTESTATION_BYTES)
    else {
        return Ok(false);
    };
    let identity = inspect_native_engineering_identity(
        connection,
        attestation.run(),
        roster.as_ref().map(|snapshot| snapshot.roster()),
    )
    .await?;
    if !identity.matches() {
        return Ok(false);
    }
    let active = read_active(
        &mut PgEngineeringVerificationRead::new(connection),
        &ActiveVerificationQuery {
            company_id: company.as_str(),
            run: attestation.run(),
            source_fingerprint: attestation.source_fingerprint(),
            software_version: attestation.software_version(),
            file_manifest_sha256: attestation.file_manifest_sha256(),
        },
    )
    .await?;
    if !active {
        return Ok(false);
    }
    identity.require_current(connection).await?;
    Ok(capture_attested_native_roster_snapshot(
        &configuration,
        &artifact,
        MAX_ATTESTATION_BYTES,
    ).as_ref() == Some(&(attestation, roster)))
}

#[cfg(not(unix))]
async fn engineering_detail_release(
    _connection: &mut PgConnection,
    _company: &CompanyId,
) -> Result<bool, Error> {
    Ok(false)
}

/// Retained `sales.portal` purchase purpose plus the Customer Authority release
/// gate. Invite prepares new work; resend settles an existing invitation.
async fn require_invitation_entitlement(
    connection: &mut PgConnection,
    actor: &AccessActor,
    action: InvitationAction,
    now: i64,
) -> Result<(), BusinessError> {
    let mode = package_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    if std::env::var("NODE_ENV").ok().as_deref() == Some("production")
        && !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM engineering_verification_contexts e \
             WHERE e.company_id=$1 AND e.enabled \
             AND e.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
        )
        .bind(actor.company_id.as_str())
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FEATURE_COMING_SOON",
            "Customer access is not released for this Company.",
        ));
    }
    let purpose = match action {
        InvitationAction::Invite => CapabilityPurpose::NewWork,
        InvitationAction::Resend => CapabilityPurpose::SettleExisting,
    };
    let catalogue = current_package_catalogue()?;
    PgCapabilityDecisionReader::new(actor.company_id.clone(), connection, &catalogue)
        .require("sales.portal", purpose, mode, TimestampMillis::new(now))
        .await
        .map(|_| ())
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable(),
        })
}

pub struct InvitationArgs {
    binding_id: String,
    holding_slug: String,
    command_input: InvitationCommand,
    idempotency_key: String,
}

impl<C: Clock + Send + Sync + 'static> CustomerAuthorityService<C> {
    /// Portal invitation issue/resend for one approved binding.
    pub async fn invitation<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        args: InvitationArgs,
    ) -> Result<CustomerAccessHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let InvitationArgs {
            binding_id,
            holding_slug,
            command_input,
            idempotency_key,
        } = args;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let binding_id = binding_id.clone();
                    let holding_slug = holding_slug.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        current.require_permission("commerce.sales")?;
                        let actor = access_actor(current)?;
                        let now = clock.now().get();
                        let secret = std::env::var("BETTER_AUTH_SECRET")
                            .map_err(|_| {
                                erpx_platform_shared_server::public::BusinessError::new(
                                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                                    "INVITATION_SIGNING_SECRET_UNAVAILABLE",
                                    "The invitation signing secret is unavailable.",
                                )
                            })
                            .map_err(PgTransactionError::Business)?;
                        require_invitation_entitlement(
                            connection,
                            &actor,
                            command_input.action,
                            now,
                        )
                        .await?;
                        let mut repository = PgPortalInvitation::new(connection);
                        let data = issue_invitation(
                            &mut repository,
                            &actor,
                            &binding_id,
                            &idempotency_key,
                            command_input,
                            &secret,
                            &holding_slug,
                            now,
                        )
                        .await?;
                        Ok(CustomerAccessHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Immutable Portal invitation history for one binding.
    pub async fn invitation_history<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        binding_id: String,
    ) -> Result<CustomerAccessHttpResponse, Error>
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
                CustomerAuthoritySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let binding_id = binding_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = access_actor(current)?;
                        let now = clock.now().get();
                        actor.require_read(now)?;
                        actor.require_sales(now)?;
                        access_detail(
                            &mut PgCustomerAccess::new(connection), &actor, &binding_id, now,
                        )
                        .await?;
                        let mut repository = PgPortalInvitation::new(connection);
                        let history = invitation_history(&mut repository, &binding_id).await?;
                        Ok(CustomerAccessHttpResponse {
                            data: history.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> CustomerAccessHttpBackend for CustomerAuthorityBackend<C> {
    fn execute<'a>(
        &'a self,
        request: CustomerAccessHttpRequest<'a>,
    ) -> CustomerAccessHttpFuture<'a, CustomerAccessHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match request.command {
                CustomerAccessHttpCommand::BrowserSources => {
                    let selection = CapturedHoldingMutation::capture(
                        request.headers, selection.branch_slug, selection.department_slug,
                    );
                    let workspace = self
                        .service
                        .workspace_inner(
                            request.host,
                            proof,
                            move || selection.resolve_rendered_read(),
                            false,
                        )
                        .await
                        .map_err(business)?;
                    Ok(CustomerAccessHttpResponse {
                        data: workspace.data,
                        context: Value::Null,
                    })
                }
                CustomerAccessHttpCommand::BrowserPost { body, idempotency_key } => {
                    let selection = CapturedHoldingMutation::capture(
                        request.headers, selection.branch_slug, selection.department_slug,
                    ).resolve()?;
                    self.service.browser_post(
                        request.host, request.holding_slug, proof, selection, body, idempotency_key,
                    ).await.map_err(business)
                }
                CustomerAccessHttpCommand::Workspace => self
                    .service
                    .workspace(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business),
                CustomerAccessHttpCommand::Detail { binding_id } => self
                    .service
                    .detail(request.host, proof, move || Ok(selection), binding_id)
                    .await
                    .map_err(business),
                CustomerAccessHttpCommand::PublicDetail { binding_id } => {
                    let selection = CapturedHoldingMutation::capture(
                        request.headers, selection.branch_slug, selection.department_slug,
                    );
                    self.service
                        .public_detail(request.host, proof, move || selection.resolve_rendered_read(), binding_id)
                        .await
                        .map_err(business)
                }
                CustomerAccessHttpCommand::Request {
                    body,
                    idempotency_key,
                } => {
                    let command_input: AccessRequest =
                        serde_json::from_value(body).map_err(|_| invalid_request())?;
                    self.service
                        .request(
                            request.host,
                            proof,
                            move || Ok(selection),
                            command_input,
                            idempotency_key,
                        )
                        .await
                        .map_err(business)
                }
                CustomerAccessHttpCommand::Change {
                    binding_id,
                    body,
                    idempotency_key,
                } => {
                    let command_input: AccessChange =
                        serde_json::from_value(body).map_err(|_| invalid_request())?;
                    self.service
                        .change(
                            request.host,
                            proof,
                            move || Ok(selection),
                            binding_id,
                            command_input,
                            idempotency_key,
                        )
                        .await
                        .map_err(business)
                }
                CustomerAccessHttpCommand::Invitation {
                    binding_id,
                    body,
                    idempotency_key,
                } => {
                    let command_input: InvitationCommand = InvitationCommand::parse(&body)
                        .map_err(PgTransactionError::Business)
                        .map_err(|error: PgTransactionError<BusinessError>| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => unavailable(),
                        })?;
                    let holding_slug = request.holding_slug.to_owned();
                    self.service
                        .invitation(
                            request.host,
                            proof,
                            move || Ok(selection),
                            InvitationArgs {
                                binding_id,
                                holding_slug,
                                command_input,
                                idempotency_key,
                            },
                        )
                        .await
                        .map_err(business)
                }
                CustomerAccessHttpCommand::InvitationHistory { binding_id } => self
                    .service
                    .invitation_history(request.host, proof, move || Ok(selection), binding_id)
                    .await
                    .map_err(business),
            }
        })
    }

    fn execute_read<'a>(
        &'a self,
        request: CustomerAccessReadRequest<'a>,
    ) -> CustomerAccessHttpFuture<'a, Option<Value>> {
        Box::pin(async move { self.read_executor.execute(request.kind, request.values).await })
    }
}

#[derive(Clone)]
enum BrowserAccessWrite {
    Request(AccessRequest),
    Change(String, AccessChange),
    Invitation(String, InvitationCommand),
}

impl BrowserAccessWrite {
    fn parse(body: &Value) -> Result<Self, BusinessError> {
        let data = body.as_object().ok_or_else(invalid_request)?;
        let project = |fields: &[&str]| Value::Object(fields.iter()
            .filter_map(|name| data.get(*name).map(|value| ((*name).to_owned(), value.clone())))
            .collect());
        let id = data.get("id").and_then(Value::as_str);
        let action = data.get("action").and_then(Value::as_str);
        match (id, action) {
            (None, _) if !data.contains_key("action") => {
                serde_json::from_value(project(&["orderId", "sourceVersion", "email", "expiresAt", "reason"]))
                    .map(Self::Request).map_err(|_| invalid_request())
            }
            (Some(id), Some("approve" | "reject" | "revoke")) => {
                let command = serde_json::from_value(project(&["action", "expectedVersion", "reason"]))
                    .map_err(|_| invalid_request())?;
                Ok(Self::Change(id.to_owned(), command))
            }
            (Some(id), Some("invite" | "resend")) => {
                let command = InvitationCommand::parse(&project(&["action", "expectedVersion", "reason"]))?;
                Ok(Self::Invitation(id.to_owned(), command))
            }
            _ => Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_CUSTOMER_ACCESS_CONFIGURATION_REQUIRED",
                "Customer access commands require the native Customer Authority service.",
            )),
        }
    }

    fn purchase(&self) -> (Option<&str>, CapabilityPurpose) {
        match self {
            Self::Request(_) => (None, CapabilityPurpose::NewWork),
            Self::Change(id, command) => (
                Some(id),
                if command.action == AccessAction::Approve { CapabilityPurpose::NewWork }
                else { CapabilityPurpose::SettleExisting },
            ),
            Self::Invitation(id, command) => (
                Some(id),
                if command.action == InvitationAction::Invite { CapabilityPurpose::NewWork }
                else { CapabilityPurpose::SettleExisting },
            ),
        }
    }
}

async fn require_browser_purchase(
    connection: &mut PgConnection,
    actor: &AccessActor,
    command: &BrowserAccessWrite,
    now: TimestampMillis,
) -> Result<(), Error> {
    let mode = public_detail_package_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    require_public_detail_release(connection, &actor.company_id).await?;
    let (id, purpose) = command.purchase();
    if let Some(id) = id
        && !PgCustomerAccess::new(connection).purchase_source_visible(actor, id).await? {
            return Err(binding_not_found().into());
        }
    let catalogue = current_package_catalogue()?;
    let access = PgCapabilityDecisionReader::new(actor.company_id.clone(), connection, &catalogue)
        .access("sales.portal", mode, now)
        .await?;
    if !access.history {
        return Err(BusinessError::new(
            FailureKind::Forbidden, access.codes.history.as_code(), "This package does not permit the requested work.",
        ).into());
    }
    let permitted = match purpose {
        CapabilityPurpose::NewWork => access.new_work,
        CapabilityPurpose::SettleExisting => access.settle_existing,
        CapabilityPurpose::History => access.history,
    };
    if !permitted {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "CUSTOMER_ACCESS_PURCHASE_REQUIRED",
            "Your current Company package does not include this customer access command.",
        ).into());
    }
    Ok(())
}

impl<C: Clock + Send + Sync + 'static> CustomerAuthorityService<C> {
    async fn browser_post(
        &self,
        host: &str,
        holding_slug: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        body: Value,
        idempotency_key: String,
    ) -> Result<CustomerAccessHttpResponse, Error> {
        use erpx_customer_authority_server::public::portal_support_commands::staff_browser_command;

        let key = CommandKey::new(idempotency_key)?;
        if let Some(command) = staff_browser_command(&body)? {
            let support = crate::portal_support_commands::PortalSupportService::from_runtime(
                self.authorizer.clone(),
                crate::portal_support_commands::PortalSupportConfiguration::new(
                    self.configuration.holding.clone(), self.configuration.company.clone(),
                ),
                self.clock.clone(),
            );
            let mut reply = support.execute(host, proof, selection, key.as_str().to_owned(), command).await?;
            erpx_work_projection_server::public::work_navigation_http::canonical_destination_links(&mut reply.data);
            return Ok(CustomerAccessHttpResponse { data: reply.data, context: reply.context });
        }
        let command = BrowserAccessWrite::parse(&body)?;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let slug = holding_slug.to_owned();
        let clock = self.clock.clone();
        self.authorizer.execute_with_sources_deferred(
            host, proof, move || Ok(selection), Self::access(), CustomerAuthoritySources,
            move |connection, current| {
                let (holding, company, slug, clock, command, key) = (
                    holding.clone(), company.clone(), slug.clone(), clock.clone(), command.clone(), key.clone(),
                );
                Box::pin(async move {
                    if current.holding_id() != &holding || current.selection().workspace().company_id != company {
                        return Err(scope().into());
                    }
                    let actor = access_actor(current)?;
                    let now = clock.now();
                    actor.require_read(now.get())?;
                    actor.require_sales(now.get())?;
                    require_browser_purchase(connection, &actor, &command, now).await?;
                    let mut data = match command {
                        BrowserAccessWrite::Request(input) =>
                            request_access(&mut PgCustomerAccess::new(connection), &actor, &key, &input, now.get()).await?,
                        BrowserAccessWrite::Change(id, input) =>
                            change_access(&mut PgCustomerAccess::new(connection), &actor, &key, &id, &input, now.get()).await?,
                        BrowserAccessWrite::Invitation(id, input) => {
                            let secret = std::env::var("BETTER_AUTH_SECRET").map_err(|_| BusinessError::new(
                                FailureKind::Unavailable,
                                "INVITATION_SIGNING_SECRET_UNAVAILABLE",
                                "The invitation signing secret is unavailable.",
                            ))?;
                            issue_invitation(&mut PgPortalInvitation::new(connection), &actor, &id, key.as_str(), input, &secret, &slug, now.get()).await?
                        }
                    };
                    erpx_work_projection_server::public::work_navigation_http::canonical_destination_links(&mut data);
                    Ok(CustomerAccessHttpResponse { data, context: context(current) })
                })
            },
        ).await
    }
}

// Retain the router constructor in feature-specific builds.
#[allow(dead_code)]
fn _router(targets: Vec<CustomerAccessHttpTarget>) -> Result<axum::Router, BusinessError> {
    erpx_customer_authority_server::public::access_http::customer_access_http_router(targets)
}


impl<C: Clock + Send + Sync + 'static> AccessSourcesBackend for CustomerAuthorityBackend<C> {
    fn execute<'a>(
        &'a self,
        request: AccessSourcesRequest<'a>,
    ) -> SourcesFuture<'a, Vec<AccessSourceRow>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .access_sources(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }
}


impl<C: Clock + Send + Sync + 'static> SalesReviewCountsBackend for CustomerAuthorityBackend<C> {
    fn execute<'a>(
        &'a self,
        request: SalesReviewCountsRequest<'a>,
    ) -> ReviewCountsFuture<'a, Vec<ReviewCount>> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let scopes = self.scopes.slugs(request.headers);
            let (branch, department) = scopes.as_ref().cloned().unwrap_or_default();
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            self.service
                .sales_review_counts(request.host, inbound.into_proof(), move || {
                    scopes?;
                    selection.resolve_rendered_read()
                })
                .await
                .map_err(business)
        })
    }
}

pub struct CustomerAuthorityWave3PgExecutor {
    pools: BTreeMap<String, DatabasePool>,
}

impl CustomerAuthorityWave3PgExecutor {
    pub fn new(pools: BTreeMap<String, DatabasePool>) -> Self {
        Self { pools }
    }

    fn pool(&self, scope: &str) -> Result<DatabasePool, BusinessError> {
        self.pools.get(scope).cloned().ok_or_else(wave3_unavailable)
    }
}

fn wave3_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_WAVE3_UNAVAILABLE",
        "The Customer Authority write is unavailable.",
    )
}

impl crate::customer_authority_owner_writes::CustomerAuthorityWave3Executor
    for CustomerAuthorityWave3PgExecutor
{
    fn execute<'a>(
        &'a self,
        _scope: &'a str,
        kind: &'a str,
        values: &'a [Value],
        now: i64,
        _key: &'a str,
    ) -> CustomerAuthorityWave3Future<'a> {
        Box::pin(async move {
            plan_customer_authority_wave3(&CustomerAuthorityWave3Command {
                kind: kind.to_owned(),
                values: values.to_vec(),
                now,
            })
        })
    }

    fn execute_plan<'a>(
        &'a self,
        scope: &'a str,
        kind: &'a str,
        values: &'a [Value],
        now: i64,
        _key: &'a str,
    ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
        Box::pin(async move {
            let command = CustomerAuthorityWave3Command {
                kind: kind.to_owned(),
                values: values.to_vec(),
                now,
            };
            plan_customer_authority_wave3(&command)?;
            let pool = self.pool(scope)?;
            let value = PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    Box::pin(async move {
                        execute_customer_authority_wave3(connection, &command).await
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => wave3_unavailable(),
                })?;
            Ok(Some(value))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn read_executor_without_pool_preserves_planner_fallback() {
        let executor = CustomerAuthorityReadExecutor::default();
        assert_eq!(
            executor
                .execute(
                    "customer_authority_rd_access_events",
                    &[serde_json::json!("binding-1")],
                )
                .await
                .unwrap(),
            None
        );
        assert_eq!(executor.execute("bogus.read", &[]).await.unwrap(), None);
    }

    #[tokio::test]
    async fn read_executor_with_pool_skips_non_execute_kinds() {
        let executor = CustomerAuthorityReadExecutor::new(pool());
        assert_eq!(executor.execute("bogus.read", &[]).await.unwrap(), None);
    }

    #[tokio::test]
    async fn wave3_executor_rejects_unsupported_kind_before_pool() {
        let executor = CustomerAuthorityWave3PgExecutor::new(BTreeMap::from([(
            "acme".to_owned(),
            pool(),
        )]));
        let error = crate::customer_authority_owner_writes::CustomerAuthorityWave3Executor::execute(
            &executor,
            "acme",
            "bogus.kind",
            &[],
            0,
            "key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_WRITE_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[tokio::test]
    async fn wave3_execute_plans_without_pool() {
        let executor = CustomerAuthorityWave3PgExecutor::new(BTreeMap::new());
        let statement = crate::customer_authority_owner_writes::CustomerAuthorityWave3Executor::execute(
            &executor,
            "unknown-tenant",
            "portal_evidence_event",
            &[
                serde_json::json!("event-1"),
                serde_json::json!("binding-1"),
                serde_json::json!(1),
                serde_json::json!("actor-1"),
                serde_json::json!("bound"),
                serde_json::json!(2),
            ],
            0,
            "key-1",
        )
        .await
        .unwrap();
        assert!(statement.sql.contains("customer_access_events"));
    }

    #[tokio::test]
    async fn wave3_execute_plan_rejects_unknown_kind_before_pool() {
        let executor = CustomerAuthorityWave3PgExecutor::new(BTreeMap::new());
        let error =
            crate::customer_authority_owner_writes::CustomerAuthorityWave3Executor::execute_plan(
                &executor,
                "unknown-tenant",
                "bogus.kind",
                &[],
                0,
                "key-1",
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_WRITE_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[tokio::test]
    async fn wave3_execute_plan_fails_closed_for_unknown_scope() {
        let executor = CustomerAuthorityWave3PgExecutor::new(BTreeMap::new());
        let error =
            crate::customer_authority_owner_writes::CustomerAuthorityWave3Executor::execute_plan(
                &executor,
                "unknown-tenant",
                "portal_evidence_event",
                &[
                    serde_json::json!("event-1"),
                    serde_json::json!("binding-1"),
                    serde_json::json!(1),
                    serde_json::json!("actor-1"),
                    serde_json::json!("bound"),
                    serde_json::json!(2),
                ],
                0,
                "key-1",
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn company_switch_invalidates_scope() {
        let configured = CompanyId::new("company-a").unwrap();
        let other = CompanyId::new("company-b").unwrap();
        require_company(&configured, &configured).unwrap();
        let error = require_company(&configured, &other).unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }
}
