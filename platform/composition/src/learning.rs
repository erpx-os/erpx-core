//! Native Learning read assembly. Current Account/Holding authority remains
//! with the selected coordinator; owner ports supply the bounded workspace,
//! assignment detail and eligibility facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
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
use erpx_learning_server::public::eligibility_facts::{
    BenefitConsumptionActor, BenefitConsumptionCommand, EligibilityQuery, consume_benefit,
    learning_eligibility_facts, lock_learning_benefit_sources,
};
use erpx_learning_server::public::learning::{
    AssignmentChange, AssignmentQueueQuery, AssignmentRequest, CertificateRevocation,
    CourseChange, CourseRequest, LearningActor, PgLearning, change_assignment, change_course,
    create_assignment, create_course, learning_assignment_queue, learning_course, learning_detail,
    learning_workspace, revoke_certificate,
};
use erpx_learning_server::public::learning_http::{
    LearningHttpBackend, LearningHttpCommand, LearningHttpFuture, LearningHttpMetricSource,
    LearningHttpRequest, LearningHttpResponse, LearningHttpTarget, learning_http_router,
};
use erpx_learning_server::public::executive_evidence::{
    LearningMetricAuthority, LearningMetricProjection, LearningMetricScope,
    read_learning_metric_projection, read_learning_metric_sources,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeSet;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LEARNING_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEARNING_UNAVAILABLE",
        "The Learning workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct LearningSources;

impl HoldingWorkSourcePreparation for LearningSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct LearningConfiguration {
    holding: HoldingId,
    companies: Arc<BTreeSet<CompanyId>>,
    executive_reads: bool,
}

impl LearningConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId, executive_reads: bool) -> Self {
        Self {
            holding,
            companies: Arc::new(BTreeSet::from([company])),
            executive_reads,
        }
    }

    pub fn with_companies(
        holding: HoldingId,
        companies: BTreeSet<CompanyId>,
        executive_reads: bool,
    ) -> Self {
        Self {
            holding,
            companies: Arc::new(companies),
            executive_reads,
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

    pub(crate) fn resolve_read(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        let captured =
            CapturedHoldingMutation::capture(headers, branch.clone(), department.clone());
        if let Ok(request) = captured.resolve_rendered_read() {
            return if self.companies.contains(&request.company_id) {
                Ok(request)
            } else {
                Err(scope())
            };
        }
        let Some(company) = self.company() else {
            return Err(scope());
        };
        CapturedHoldingMutation::capture(headers, branch, department).resolve_read(company.clone())
    }
}

pub(crate) fn learning_actor(current: &AuthorizedWorkContext) -> Result<LearningActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(LearningActor {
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
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    json!({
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
pub enum AssignmentCommand {
    CreateCourse {
        input: CourseRequest,
        idempotency_key: String,
    },
    ChangeCourse {
        course_id: String,
        input: CourseChange,
        idempotency_key: String,
    },
    Create {
        input: AssignmentRequest,
        idempotency_key: String,
    },
    Change {
        assignment_id: String,
        input: AssignmentChange,
        idempotency_key: String,
    },
    Revoke {
        certificate_id: String,
        input: CertificateRevocation,
        idempotency_key: String,
    },
}

pub struct LearningService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: LearningConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> LearningService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LearningConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn configuration(&self) -> &LearningConfiguration {
        &self.configuration
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: Some("learning".into()),
            destination: "learning".into(),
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
        let configuration = self.configuration.clone();
        move || {
            let mut request = input()?;
            if !configuration.companies().contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn executive_metric<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        projection: LearningMetricProjection,
        source: Option<LearningHttpMetricSource>,
        access_only: bool,
    ) -> Result<LearningHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.configuration.executive_reads {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "METRIC_SOURCE_UNAVAILABLE",
                "This Learning metric requires a verified feature release.",
            )
            .into());
        }
        // Mirrors the retained development rollout switch: invalid values
        // fail closed as PACKAGE_ENFORCEMENT_CONFIGURATION and non-disabled
        // modes stay local-only (PACKAGE_ENFORCEMENT_ENVIRONMENT).
        let package_mode =
            match crate::work_probe::package_mode("ERPX_LEARNING_PACKAGE_ENFORCEMENT") {
                Ok(mode) => mode,
                Err(error) => return Err(error.into()),
            };
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer.execute_with_sources_deferred(
            host, proof, self.input(input), Self::access(), LearningSources,
            move |connection, current| {
                let configuration = configuration.clone();
                let source = source.clone();
                let now = clock.now();
                Box::pin(async move {
                    let selected = current.selection();
                    let workspace = selected.workspace();
                    if !configuration.allows(current.holding_id(), &workspace.company_id) {
                        return Err(scope().into());
                    }
                    let company = workspace.company_id.clone();
                    current.require_permission("records.read")?;
                    if package_mode == PackageEnforcementMode::Enforced {
                        let mut capabilities = vec!["learn.assignments".to_owned()];
                        if matches!(projection, LearningMetricProjection::Completions { .. }) {
                            capabilities.push("learn.results".to_owned());
                        }
                        let catalogue = current_package_catalogue().map_err(|_| unavailable())?;
                        let history = PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue)
                            .accesses(&capabilities, package_mode, now).await?;
                        if !capabilities.iter().all(|id| history.get(id).is_some_and(|entry| entry.history)) {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "METRIC_SOURCE_UNAVAILABLE",
                                "This Learning metric requires its purchased history and current source authority.",
                            ).into());
                        }
                    }
                    if access_only {
                        return Ok(LearningHttpResponse {
                            data: serde_json::json!({"available": true}),
                            context: context(current),
                        });
                    }
                    let assignment = selected.assignment();
                    let node = assignment.scope_node_id.as_ref().map(|id| id.as_str());
                    let authority = match assignment.scope_kind {
                        WorkScopeKind::Holding => LearningMetricAuthority::Holding,
                        WorkScopeKind::Branch => LearningMetricAuthority::Branch(node.ok_or_else(scope)?),
                        WorkScopeKind::Department => LearningMetricAuthority::Department(node.ok_or_else(scope)?),
                    };
                    let scope = LearningMetricScope {
                        company: company.as_str(),
                        branch: workspace.branch_id.as_ref().map(|id| id.as_str()),
                        department: workspace.department_id.as_ref().map(|id| id.as_str()),
                        authority,
                    };
                    let data = match source {
                        Some(source) => serde_json::to_value(
                            read_learning_metric_sources(connection, projection, scope, source.selection()).await?,
                        ),
                        None => serde_json::to_value(
                            read_learning_metric_projection(connection, projection, scope).await?,
                        ),
                    }.map_err(|_| unavailable())?;
                    Ok(LearningHttpResponse { data, context: context(current) })
                })
            },
        ).await
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        personal: bool,
    ) -> Result<LearningHttpResponse, Error>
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
                LearningSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = learning_actor(current)?;
                        let mut repository = PgLearning::new(connection);
                        let data = learning_workspace(&mut repository, &actor, personal, now.get())
                            .await?;
                        Ok(LearningHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn assignment_queue<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        personal: bool,
        query: AssignmentQueueQuery,
    ) -> Result<LearningHttpResponse, Error>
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
                LearningSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let query = query.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = learning_actor(current)?;
                        let mut repository = PgLearning::new(connection);
                        let data = learning_assignment_queue(
                            &mut repository,
                            &actor,
                            personal,
                            &query,
                            now.get(),
                        )
                        .await?;
                        Ok(LearningHttpResponse {
                            data,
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
        assignment_id: String,
    ) -> Result<LearningHttpResponse, Error>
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
                LearningSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let assignment_id = assignment_id.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = learning_actor(current)?;
                        let mut repository = PgLearning::new(connection);
                        let data =
                            learning_detail(&mut repository, &actor, &assignment_id, now.get())
                                .await?;
                        Ok(LearningHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn course_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        course_id: String,
    ) -> Result<LearningHttpResponse, Error>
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
                LearningSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let course_id = course_id.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = learning_actor(current)?;
                        let mut repository = PgLearning::new(connection);
                        let data =
                            learning_course(&mut repository, &actor, &course_id, now.get())
                                .await?;
                        Ok(LearningHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn eligibility<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: EligibilityQuery,
    ) -> Result<LearningHttpResponse, Error>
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
                LearningSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let query = query.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = learning_actor(current)?;
                        let mut repository = PgLearning::new(connection);
                        let data =
                            learning_eligibility_facts(&mut repository, &actor, &query, now.get())
                                .await?;
                        Ok(LearningHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn assignment_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: AssignmentCommand,
    ) -> Result<LearningHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        let input_configuration = configuration.clone();
        let input = move || {
            let mut request = input()?;
            if !input_configuration.companies().contains(&request.company_id) {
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
                    module: Some("learning".into()),
                    destination: "learning".into(),
                    api: true,
                },
                LearningSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = learning_actor(current)?;
                        let now = clock.now();
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let evidence_scope = (
                            workspace.company_id.clone(),
                            current.user_id().as_str().to_owned(),
                            workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
                            workspace.department_id.as_ref().map(|id| id.as_str().to_owned()),
                        );
                        let data = match command {
                            AssignmentCommand::CreateCourse {
                                input,
                                idempotency_key,
                            } => {
                                let key = erpx_platform_shared_server::public::CommandKey::new(
                                    idempotency_key,
                                )?;
                                let mut repository = PgLearning::new(connection);
                                create_course(&mut repository, &actor, &key, &input, now.get())
                                    .await?
                            }
                            AssignmentCommand::ChangeCourse {
                                course_id,
                                input,
                                idempotency_key,
                            } => {
                                let key = erpx_platform_shared_server::public::CommandKey::new(
                                    idempotency_key,
                                )?;
                                let mut repository = PgLearning::new(connection);
                                change_course(
                                    &mut repository,
                                    &actor,
                                    &key,
                                    &course_id,
                                    &input,
                                    now.get(),
                                )
                                .await?
                            }
                            AssignmentCommand::Create {
                                input,
                                idempotency_key,
                            } => {
                                let key = erpx_platform_shared_server::public::CommandKey::new(
                                    idempotency_key,
                                )?;
                                let (company_id, actor_id, branch_id, department_id) =
                                    evidence_scope.clone();
                                let mut evidence = erpx_files_server::public::learning_evidence::PgLearningEvidence::new(
                                    company_id, actor_id, branch_id, department_id, now,
                                );
                                let mut repository =
                                    PgLearning::with_evidence(connection, &mut evidence);
                                create_assignment(&mut repository, &actor, &key, &input, now.get())
                                    .await?
                            }
                            AssignmentCommand::Change {
                                assignment_id,
                                input,
                                idempotency_key,
                            } => {
                                let key = erpx_platform_shared_server::public::CommandKey::new(
                                    idempotency_key,
                                )?;
                                let (company_id, actor_id, branch_id, department_id) =
                                    evidence_scope.clone();
                                let mut evidence = erpx_files_server::public::learning_evidence::PgLearningEvidence::new(
                                    company_id, actor_id, branch_id, department_id, now,
                                );
                                let mut repository =
                                    PgLearning::with_evidence(connection, &mut evidence);
                                change_assignment(
                                    &mut repository,
                                    &actor,
                                    &key,
                                    &assignment_id,
                                    &input,
                                    now.get(),
                                )
                                .await?
                            }
                            AssignmentCommand::Revoke {
                                certificate_id,
                                input,
                                idempotency_key,
                            } => {
                                let key = erpx_platform_shared_server::public::CommandKey::new(
                                    idempotency_key,
                                )?;
                                let (company_id, actor_id, branch_id, department_id) =
                                    evidence_scope.clone();
                                let mut evidence = erpx_files_server::public::learning_evidence::PgLearningEvidence::new(
                                    company_id, actor_id, branch_id, department_id, now,
                                );
                                let mut repository =
                                    PgLearning::with_evidence(connection, &mut evidence);
                                revoke_certificate(
                                    &mut repository,
                                    &actor,
                                    &key,
                                    &certificate_id,
                                    &input,
                                    now.get(),
                                )
                                .await?
                            }
                        };
                        Ok(LearningHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn consume_benefit<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command_input: BenefitConsumptionCommand,
        idempotency_key: String,
    ) -> Result<LearningHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        let input_configuration = configuration.clone();
        let input = move || {
            let mut request = input()?;
            if !input_configuration.companies().contains(&request.company_id) {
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
                Self::access(),
                LearningSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let command_input = command_input.clone();
                    let idempotency_key = idempotency_key.clone();
                    let now = clock.now();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let actor = BenefitConsumptionActor {
                            user_id: current.user_id().clone(),
                            assignment_id: assignment.id.clone(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let key =
                            erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                        lock_learning_benefit_sources(connection).await?;
                        let mut repository = PgLearning::new(connection);
                        let data = consume_benefit(
                            &mut repository,
                            &actor,
                            &key,
                            &command_input,
                            now.get(),
                        )
                        .await?;
                        Ok(LearningHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct LearningBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<LearningService<C>>,
}

impl<C: Clock + Send + Sync + 'static> LearningBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<LearningService<C>>,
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
        complete: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let captured =
            CapturedHoldingMutation::capture(headers, branch.clone(), department.clone());
        let selection = if complete {
            captured.resolve()?
        } else {
            self.service
                .configuration()
                .resolve_read(headers, branch, department)?
        };
        Ok((inbound.into_proof(), selection))
    }
}

impl<C: Clock + Send + Sync + 'static> LearningHttpBackend for LearningBackend<C> {
    fn execute<'a>(
        &'a self,
        request: LearningHttpRequest<'a>,
    ) -> LearningHttpFuture<'a, LearningHttpResponse> {
        Box::pin(async move {
            let complete = matches!(
                request.command,
                LearningHttpCommand::ExecutiveMetric { .. }
                    | LearningHttpCommand::ConsumeBenefit { .. }
                    | LearningHttpCommand::CreateCourse { .. }
                    | LearningHttpCommand::ChangeCourse { .. }
                    | LearningHttpCommand::CreateAssignment { .. }
                    | LearningHttpCommand::ChangeAssignment { .. }
                    | LearningHttpCommand::RevokeCertificate { .. }
            );
            let (proof, selection) = self.context(request.headers, complete)?;
            match request.command {
                LearningHttpCommand::ExecutiveMetric { projection, source, access_only } => {
                    self.service
                        .executive_metric(
                            request.host,
                            proof,
                            move || Ok(selection),
                            projection,
                            source,
                            access_only,
                        )
                        .await
                        .map_err(business)
                }

                LearningHttpCommand::Workspace { personal } => self
                    .service
                    .workspace(request.host, proof, move || Ok(selection), personal)
                    .await
                    .map_err(business),
                LearningHttpCommand::AssignmentQueue { personal, query } => self
                    .service
                    .assignment_queue(
                        request.host,
                        proof,
                        move || Ok(selection),
                        personal,
                        query,
                    )
                    .await
                    .map_err(business),
                LearningHttpCommand::Detail { assignment_id } => self
                    .service
                    .detail(request.host, proof, move || Ok(selection), assignment_id)
                    .await
                    .map_err(business),
                LearningHttpCommand::CourseDetail { course_id } => self
                    .service
                    .course_detail(request.host, proof, move || Ok(selection), course_id)
                    .await
                    .map_err(business),
                LearningHttpCommand::EligibilityFacts { query } => self
                    .service
                    .eligibility(request.host, proof, move || Ok(selection), query)
                    .await
                    .map_err(business),
                LearningHttpCommand::ConsumeBenefit {
                    input,
                    idempotency_key,
                } => self
                    .service
                    .consume_benefit(
                        request.host,
                        proof,
                        move || Ok(selection),
                        input,
                        idempotency_key,
                    )
                    .await
                    .map_err(business),
                LearningHttpCommand::CreateCourse {
                    input,
                    idempotency_key,
                } => self
                    .service
                    .assignment_command(
                        request.host,
                        proof,
                        move || Ok(selection),
                        AssignmentCommand::CreateCourse {
                            input,
                            idempotency_key,
                        },
                    )
                    .await
                    .map_err(business),
                LearningHttpCommand::ChangeCourse {
                    course_id,
                    input,
                    idempotency_key,
                } => self
                    .service
                    .assignment_command(
                        request.host,
                        proof,
                        move || Ok(selection),
                        AssignmentCommand::ChangeCourse {
                            course_id,
                            input,
                            idempotency_key,
                        },
                    )
                    .await
                    .map_err(business),
                LearningHttpCommand::CreateAssignment {
                    input,
                    idempotency_key,
                } => self
                    .service
                    .assignment_command(
                        request.host,
                        proof,
                        move || Ok(selection),
                        AssignmentCommand::Create {
                            input,
                            idempotency_key,
                        },
                    )
                    .await
                    .map_err(business),
                LearningHttpCommand::ChangeAssignment {
                    assignment_id,
                    input,
                    idempotency_key,
                } => self
                    .service
                    .assignment_command(
                        request.host,
                        proof,
                        move || Ok(selection),
                        AssignmentCommand::Change {
                            assignment_id,
                            input,
                            idempotency_key,
                        },
                    )
                    .await
                    .map_err(business),
                LearningHttpCommand::RevokeCertificate {
                    certificate_id,
                    input,
                    idempotency_key,
                } => self
                    .service
                    .assignment_command(
                        request.host,
                        proof,
                        move || Ok(selection),
                        AssignmentCommand::Revoke {
                            certificate_id,
                            input,
                            idempotency_key,
                        },
                    )
                    .await
                    .map_err(business),
            }
        })
    }
}

// Retain the router constructor in feature-specific builds.
#[allow(dead_code)]
fn _router(targets: Vec<LearningHttpTarget>) -> Result<axum::Router, BusinessError> {
    learning_http_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn company(value: &str) -> CompanyId {
        CompanyId::new(value).unwrap()
    }

    fn many(count: usize) -> BTreeSet<CompanyId> {
        (0..count)
            .map(|i| company(&format!("local-co-{i}")))
            .collect()
    }

    fn selected_headers(company: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "1"),
        ] {
            headers.insert(
                name.parse::<HeaderName>().unwrap(),
                value.parse::<HeaderValue>().unwrap(),
            );
        }
        headers
    }

    #[test]
    fn allows_selected_company_in_same_holding_only() {
        let holding = HoldingId::new("h001").unwrap();
        let other = HoldingId::new("h002").unwrap();
        let configuration =
            LearningConfiguration::with_companies(holding.clone(), many(257), true);
        assert!(configuration.allows(&holding, &company("local-co-0")));
        assert!(configuration.allows(&holding, &company("local-co-256")));
        assert!(!configuration.allows(&holding, &company("local-co-257")));
        assert!(!configuration.allows(&other, &company("local-co-0")));
        let empty = LearningConfiguration::with_companies(holding.clone(), BTreeSet::new(), true);
        assert!(!empty.allows(&holding, &company("local-co-0")));
        assert_eq!(configuration.company(), None);
        let sole = LearningConfiguration::new(holding.clone(), company("local-co-0"), true);
        assert_eq!(sole.company().map(CompanyId::as_str), Some("local-co-0"));
        assert_eq!(sole.companies().len(), 1);
    }

    #[test]
    fn resolve_read_uses_selected_actor_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = LearningConfiguration::with_companies(holding, many(257), true);
        let headers = selected_headers("local-co-256");
        let request = configuration.resolve_read(&headers, None, None).unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-256");
        assert!(request.expected.is_some());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_nonmember_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = LearningConfiguration::with_companies(holding, many(257), true);
        let headers = selected_headers("local-co-999");
        let error = configuration.resolve_read(&headers, None, None).unwrap_err();
        assert_eq!(error.code, "LEARNING_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn resolve_read_without_selection_fails_closed_on_multiple_companies() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = LearningConfiguration::with_companies(holding, many(2), true);
        let error = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap_err();
        assert_eq!(error.code, "LEARNING_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn resolve_read_without_selection_uses_sole_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = LearningConfiguration::new(holding, company("local-co-0"), true);
        let request = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-0");
        assert!(request.expected.is_none());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_partial_selection() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = LearningConfiguration::new(holding, company("local-co-0"), true);
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-erpx-context-company".parse::<HeaderName>().unwrap(),
            "local-co-0".parse::<HeaderValue>().unwrap(),
        );
        let error = configuration.resolve_read(&headers, None, None).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}
