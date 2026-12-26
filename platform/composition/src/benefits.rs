//! Native Benefits enrollment workspace HTTP assembly. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! Benefits workspace, People worker/name and package entitlement facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_benefits_server::public::command::{
    BenefitCommandPorts, BenefitsCommandActor, PgBenefitsCommand,
    execute_benefits_command_with_ports,
};
use erpx_benefits_server::public::command_http::{
    BenefitsCommandHttpBackend, BenefitsCommandHttpFuture, BenefitsCommandHttpRequest,
    BenefitsCommandHttpResponse,
};
use erpx_benefits_server::public::executive_evidence::{
    BenefitEvidenceAction, BenefitEvidenceRequest, BenefitEvidenceScope,
    BenefitsExecutiveEvidenceAction, BenefitsExecutiveEvidenceHttpBackend,
    BenefitsExecutiveEvidenceHttpFuture, BenefitsExecutiveEvidenceHttpRequest,
    BenefitsExecutiveEvidenceHttpResponse, read_benefit_evidence,
};
use erpx_benefits_server::public::workspace::{
    BenefitsActor, BenefitsEntitlement, BenefitsEntitlementPort, BenefitsFuture,
    BenefitsPeoplePort, BenefitsWorker, PgBenefitsWorkspaceRead, benefits_election_detail,
    benefits_workspace,
};
use erpx_benefits_server::public::workspace_http::{
    BenefitsDetailHttpRequest, BenefitsWorkspaceHttpBackend, BenefitsWorkspaceHttpFuture,
    BenefitsWorkspaceHttpReadRequest, BenefitsWorkspaceHttpResponse,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    PurchaseWitness, current_package_catalogue, lock_commercial_authority_sources,
};
use erpx_files_server::public::benefit_evidence::PgBenefitsEvidence;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_learning_server::public::benefit_learning::PgBenefitLearning;
use erpx_people_payroll_server::public::benefit_person::{
    CurrentBenefitPerson, inspect_benefit_person, inspect_benefit_person_names,
    lock_benefit_people_sources,
};
use erpx_platform_runtime_server::public::executive_access::{
    EvidenceAccessAction, ExecutiveEvidenceAccess, record_executive_evidence_access,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
use erpx_platform_shared_server::public::{CommandKey, TimestampMillis};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "BENEFITS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BENEFITS_UNAVAILABLE",
        "The Benefits workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct BenefitsSources;

impl HoldingWorkSourcePreparation for BenefitsSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c)
                .await
                .map_err(business)?;
            lock_benefit_people_sources(c).await.map_err(business)?;
            Ok(())
        })
    }
}

#[derive(Clone, Copy)]
struct BenefitsCommandSources;

impl HoldingWorkSourcePreparation for BenefitsCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c)
                .await
                .map_err(business)?;
            lock_benefit_people_sources(c).await.map_err(business)?;
            Ok(())
        })
    }
}

pub(crate) async fn benefits_people(
    connection: &mut PgConnection,
    company: &CompanyId,
    user_id: &str,
    extra_person_ids: &[String],
) -> Result<
    (
        Option<BenefitsWorker>,
        Vec<(String, String)>,
        CurrentBenefitPerson,
    ),
    Error,
> {
    let person = inspect_benefit_person(connection, company.as_str(), user_id)
        .await
        .map_err(business)?;
    let worker = person.selected().map(|employee| BenefitsWorker {
        person_id: employee.person_id.clone(),
        engagement_id: employee.engagement_id.clone(),
    });
    let mut person_ids = extra_person_ids.to_vec();
    if let Some(worker) = &worker
        && !person_ids.iter().any(|id| id == &worker.person_id) {
            person_ids.push(worker.person_id.clone());
        }
    let names = if person_ids.is_empty() {
        Vec::new()
    } else {
        inspect_benefit_person_names(connection, company.as_str(), &person_ids)
            .await
            .map_err(business)?
    };
    Ok((worker, names, person))
}

pub(crate) async fn benefits_entitlement(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    now: TimestampMillis,
) -> Result<(BenefitsEntitlement, PurchaseWitness), Error> {
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
    let request = |purpose| PurchaseRequest {
        capabilities: vec!["people.benefits".into()],
        purpose,
        mode: PackageEnforcementMode::Enforced,
    };
    let history = reader
        .inspect(&request(CapabilityPurpose::History), now)
        .await
        .map_err(business)?;
    let new_work = reader
        .inspect(&request(CapabilityPurpose::NewWork), now)
        .await
        .map_err(business)?;
    let settle = reader
        .inspect(&request(CapabilityPurpose::SettleExisting), now)
        .await
        .map_err(business)?;
    let allowed = |inspection: &erpx_commercial_server::public::purchases::PurchaseInspection| {
        inspection
            .access
            .iter()
            .find(|access| access.capability == "people.benefits")
            .is_some_and(|access| access.allowed_by_mode)
    };
    Ok((
        BenefitsEntitlement {
            enforced: true,
            history_allowed: allowed(&history),
            new_work: allowed(&new_work),
            settle_existing: allowed(&settle),
            revision: history.revision.clone(),
        },
        history.witness.clone(),
    ))
}

pub(crate) struct BenefitsPeopleSnapshot {
    pub(crate) worker: Option<BenefitsWorker>,
    pub(crate) names: Vec<(String, String)>,
}

impl BenefitsPeoplePort for BenefitsPeopleSnapshot {
    type Error = BusinessError;

    fn worker<'a>(
        &'a mut self,
        _company: &'a CompanyId,
        _user_id: &'a str,
    ) -> BenefitsFuture<'a, Option<BenefitsWorker>, Self::Error> {
        Box::pin(async move { Ok(self.worker.clone()) })
    }

    fn employee_names<'a>(
        &'a mut self,
        _company: &'a CompanyId,
        person_ids: &'a [String],
    ) -> BenefitsFuture<'a, Vec<(String, String)>, Self::Error> {
        Box::pin(async move {
            Ok(self
                .names
                .iter()
                .filter(|(id, _)| person_ids.iter().any(|wanted| wanted == id))
                .cloned()
                .collect())
        })
    }
}

pub(crate) struct BenefitsEntitlementSnapshot(pub(crate) BenefitsEntitlement);

impl BenefitsEntitlementPort for BenefitsEntitlementSnapshot {
    type Error = BusinessError;

    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> BenefitsFuture<'a, BenefitsEntitlement, Self::Error> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

#[derive(Clone)]
pub struct BenefitsConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl BenefitsConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn benefits_work_context(current: &AuthorizedWorkContext) -> String {
    use sha2::{Digest, Sha256};
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let mut hash = Sha256::new();
    for value in [
        current.user_id().as_str(),
        current.holding_id().as_str(),
        workspace.company_id.as_str(),
        workspace
            .branch_id
            .as_ref()
            .map(|v| v.as_str())
            .unwrap_or(""),
        workspace
            .department_id
            .as_ref()
            .map(|v| v.as_str())
            .unwrap_or(""),
        assignment.id.as_str(),
        assignment.role.as_str(),
    ] {
        hash.update((value.len() as u64).to_be_bytes());
        hash.update(value.as_bytes());
    }
    hash.update(selected.revision().to_be_bytes());
    hash.update(assignment.version.to_be_bytes());
    format!("{:x}", hash.finalize())
}

pub(crate) fn benefits_actor(current: &AuthorizedWorkContext) -> Result<BenefitsActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(BenefitsActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        work_context: benefits_work_context(current),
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

pub struct BenefitsService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: BenefitsConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> BenefitsService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: BenefitsConfiguration,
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
            module: Some("benefits".into()),
            destination: "benefits".into(),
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

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        personal: bool,
    ) -> Result<BenefitsWorkspaceHttpResponse, Error>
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
                BenefitsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let personal = personal;
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = benefits_actor(current)?;
                        let now = clock.now();
                        let extra_person_ids = if !personal
                            && actor
                                .permissions
                                .iter()
                                .any(|permission| permission == "benefits.review")
                        {
                            let mut reviewer_read = PgBenefitsWorkspaceRead::new(connection);
                            reviewer_read
                                .election_person_ids(&company, 1001)
                                .await
                                .map_err(business)?
                        } else {
                            Vec::new()
                        };
                        let (worker, names, person) = benefits_people(
                            connection,
                            &company,
                            current.user_id().as_str(),
                            &extra_person_ids,
                        )
                        .await?;
                        let (entitlement, witness) =
                            benefits_entitlement(connection, &holding, &company, now).await?;
                        let workspace = {
                            let mut repository = PgBenefitsWorkspaceRead::new(connection);
                            let mut people = BenefitsPeopleSnapshot { worker, names };
                            let mut entitlement = BenefitsEntitlementSnapshot(entitlement);
                            benefits_workspace(
                                &actor,
                                personal,
                                &mut repository,
                                &mut people,
                                &mut entitlement,
                                now,
                            )
                            .await?
                        };
                        person.require_current(connection).await.map_err(business)?;
                        let catalogue = current_package_catalogue()?;
                        PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        )
                        .revalidate(&witness, now)
                        .await
                        .map_err(business)?;
                        let data = serde_json::to_value(workspace).map_err(|_| unavailable())?;
                        Ok(BenefitsWorkspaceHttpResponse {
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
        id: &str,
    ) -> Result<BenefitsWorkspaceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let id = id.to_owned();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BenefitsSources,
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
                        let actor = benefits_actor(current)?;
                        let now = clock.now();
                        let (worker, names, person) =
                            benefits_people(connection, &company, current.user_id().as_str(), &[])
                                .await?;
                        let (entitlement, witness) =
                            benefits_entitlement(connection, &holding, &company, now).await?;
                        let purchase = entitlement.purchase();
                        let detail = {
                            let mut repository = PgBenefitsWorkspaceRead::new(connection);
                            let mut people = BenefitsPeopleSnapshot { worker, names };
                            let mut entitlement_port = BenefitsEntitlementSnapshot(entitlement);
                            benefits_election_detail(
                                &actor,
                                &id,
                                &mut repository,
                                &mut people,
                                &mut entitlement_port,
                                now,
                            )
                            .await?
                        };
                        person.require_current(connection).await.map_err(business)?;
                        let catalogue = current_package_catalogue()?;
                        PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        )
                        .revalidate(&witness, now)
                        .await
                        .map_err(business)?;
                        let mut data = serde_json::to_value(detail).map_err(|_| unavailable())?;
                        let object = data.as_object_mut().ok_or_else(unavailable)?;
                        object.insert(
                            "canWrite".into(),
                            Value::Bool(
                                current
                                    .command_iam_metadata()
                                    .permissions
                                    .iter()
                                    .any(|permission| permission == "records.write"),
                            ),
                        );
                        object.insert(
                            "workContext".into(),
                            Value::String(benefits_work_context(current)),
                        );
                        if let Some(purchase) = purchase {
                            object.insert(
                                "purchase".into(),
                                serde_json::to_value(purchase).map_err(|_| unavailable())?,
                            );
                        }
                        Ok(BenefitsWorkspaceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn executive_evidence<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        action: BenefitsExecutiveEvidenceAction,
        body: &Value,
    ) -> Result<BenefitsExecutiveEvidenceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let body = body.clone();
        let owner_action = match action {
            BenefitsExecutiveEvidenceAction::Search => BenefitEvidenceAction::Search,
            BenefitsExecutiveEvidenceAction::Open => BenefitEvidenceAction::Open,
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("benefits".into()),
                    destination: "executive/benefits".into(),
                    api: true,
                },
                BenefitsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = benefits_actor(current)?;
                        let now = clock.now();
                        let (worker, _names, person) =
                            benefits_people(connection, &company, current.user_id().as_str(), &[])
                                .await?;
                        let person_id = worker.map(|worker| worker.person_id);
                        let reviewer = actor
                            .permissions
                            .iter()
                            .any(|permission| permission == "benefits.review");
                        let (entitlement, witness) =
                            benefits_entitlement(connection, &holding, &company, now).await?;
                        let request: BenefitEvidenceRequest = serde_json::from_value(body)
                            .map_err(|_| {
                                BusinessError::invalid(
                                    "EVIDENCE_INPUT_INVALID",
                                    "Use one bounded Benefits executive evidence request.",
                                )
                            })?;
                        let result = read_benefit_evidence(
                            connection,
                            &actor,
                            BenefitEvidenceScope {
                                assignment_id: current.selection().assignment().id.as_str(),
                                person_id: person_id.as_deref(),
                                reviewer,
                                history_allowed: entitlement.history_allowed,
                            },
                            owner_action,
                            request,
                        )
                        .await?;
                        record_executive_evidence_access(
                            connection,
                            ExecutiveEvidenceAccess {
                                company: company.as_str(),
                                user: current.user_id().as_str(),
                                assignment: current.selection().assignment().id.as_str(),
                                provider: "benefits-current-records",
                                metric: match owner_action {
                                    BenefitEvidenceAction::Search => "active-benefit-elections",
                                    BenefitEvidenceAction::Open => "published-benefit-plans",
                                },
                                action: match owner_action {
                                    BenefitEvidenceAction::Search => EvidenceAccessAction::Search,
                                    BenefitEvidenceAction::Open => EvidenceAccessAction::Open,
                                },
                                fields: &[
                                    "id",
                                    "status",
                                    "version",
                                    "updated_at",
                                    "effective_from",
                                    "effective_to",
                                ],
                                query_hash: result
                                    .data
                                    .get("queryHash")
                                    .and_then(Value::as_str)
                                    .ok_or_else(unavailable)?,
                                at: now.get(),
                                rows: &result.rows,
                            },
                        )
                        .await?;
                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                            .execute(&mut *connection)
                            .await?;
                        person.require_current(connection).await.map_err(business)?;
                        let catalogue = current_package_catalogue()?;
                        PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        )
                        .revalidate(&witness, now)
                        .await
                        .map_err(business)?;
                        Ok(BenefitsExecutiveEvidenceHttpResponse {
                            data: result.data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        body: &Value,
        key: &CommandKey,
    ) -> Result<BenefitsCommandHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let body = body.clone();
        let key = key.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "records.write".into(),
                    module: Some("benefits".into()),
                    destination: "benefits".into(),
                    api: true,
                },
                BenefitsCommandSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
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
                        let (worker, names, person) =
                            benefits_people(connection, &company, current.user_id().as_str(), &[])
                                .await?;
                        let (entitlement, witness) =
                            benefits_entitlement(connection, &holding, &company, now).await?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let actor = BenefitsCommandActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            work_context: benefits_work_context(current),
                            expires_at: current.expires_at(),
                        };
                        let mut repository = PgBenefitsCommand::new(connection, &actor);
                        let mut people = BenefitsPeopleSnapshot { worker, names };
                        let mut entitlement_port = BenefitsEntitlementSnapshot(entitlement);
                        let mut evidence = PgBenefitsEvidence::new(
                            workspace.company_id.clone(),
                            current.user_id().as_str().to_owned(),
                            workspace
                                .branch_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            workspace
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            now,
                        );
                        let mut learning =
                            PgBenefitLearning::new(current.user_id().as_str().to_owned(), now);
                        let mut ports = BenefitCommandPorts {
                            evidence: &mut evidence,
                            learning: &mut learning,
                        };
                        let result = execute_benefits_command_with_ports(
                            &actor,
                            &body,
                            &key,
                            &mut repository,
                            &mut people,
                            &mut entitlement_port,
                            &mut ports,
                            now,
                        )
                        .await?;
                        drop(repository);
                        person.require_current(connection).await.map_err(business)?;
                        let catalogue = current_package_catalogue()?;
                        PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        )
                        .revalidate(&witness, now)
                        .await
                        .map_err(business)?;
                        Ok(BenefitsCommandHttpResponse {
                            data: serde_json::json!({
                                "id": result.id,
                                "status": result.status,
                                "version": result.version,
                            }),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct BenefitsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BenefitsService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BenefitsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BenefitsService<C>>,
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
}

impl<C: Clock + Send + Sync + 'static> BenefitsCommandHttpBackend for BenefitsBackend<C> {
    fn command<'a>(
        &'a self,
        request: BenefitsCommandHttpRequest<'a>,
    ) -> BenefitsCommandHttpFuture<'a, BenefitsCommandHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            let revision =
                erpx_identity_access_server::public::account_inbound_http::unique_request_header(
                    request.headers,
                    "x-erpx-context-revision",
                )?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "BENEFITS_CONTEXT_REQUIRED",
                        "Use the current work revision.",
                    )
                })?
                .parse()
                .map_err(|_| {
                    BusinessError::invalid(
                        "BENEFITS_CONTEXT_REQUIRED",
                        "Use the current work revision.",
                    )
                })?;
            let assignment =
                erpx_identity_access_server::public::account_inbound_http::unique_request_header(
                    request.headers,
                    "x-erpx-context-assignment",
                )?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "BENEFITS_CONTEXT_REQUIRED",
                        "Choose the current assignment.",
                    )
                })?
                .to_owned();
            let assignment_version =
                erpx_identity_access_server::public::account_inbound_http::unique_request_header(
                    request.headers,
                    "x-erpx-context-assignment-version",
                )?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "BENEFITS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?
                .parse()
                .map_err(|_| {
                    BusinessError::invalid(
                        "BENEFITS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?;
            selection.mutation = true;
            selection.expected = Some(
                erpx_identity_access_server::public::work_context::ExpectedWorkSelection {
                    revision,
                    assignment_id: erpx_platform_shared_server::public::AssignmentId::new(assignment)?,
                    assignment_version,
                },
            );
            self.service
                .command(request.host, proof, selection, request.body, request.key)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BenefitsWorkspaceHttpBackend for BenefitsBackend<C> {
    fn read<'a>(
        &'a self,
        request: BenefitsWorkspaceHttpReadRequest<'a>,
    ) -> BenefitsWorkspaceHttpFuture<'a, BenefitsWorkspaceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let personal = request.personal;
            self.service
                .workspace(request.host, proof, move || Ok(selection), personal)
                .await
                .map_err(business)
        })
    }

    fn detail<'a>(
        &'a self,
        request: BenefitsDetailHttpRequest<'a>,
    ) -> BenefitsWorkspaceHttpFuture<'a, BenefitsWorkspaceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .detail(request.host, proof, move || Ok(selection), request.id)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BenefitsExecutiveEvidenceHttpBackend for BenefitsBackend<C> {
    fn execute<'a>(
        &'a self,
        request: BenefitsExecutiveEvidenceHttpRequest<'a>,
    ) -> BenefitsExecutiveEvidenceHttpFuture<'a, BenefitsExecutiveEvidenceHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            let header = |name: &'static str| {
                erpx_identity_access_server::public::account_inbound_http::unique_request_header(
                    request.headers,
                    name,
                )
            };
            let invalid_context = || {
                BusinessError::invalid(
                    "BENEFITS_CONTEXT_REQUIRED",
                    "Use the current work revision.",
                )
            };
            let revision = header("x-erpx-context-revision")?
                .ok_or_else(invalid_context)?
                .parse()
                .map_err(|_| invalid_context())?;
            let assignment = header("x-erpx-context-assignment")?
                .ok_or_else(invalid_context)?
                .to_owned();
            let assignment_version = header("x-erpx-context-assignment-version")?
                .ok_or_else(invalid_context)?
                .parse()
                .map_err(|_| invalid_context())?;
            selection.mutation = false;
            selection.expected = Some(
                erpx_identity_access_server::public::work_context::ExpectedWorkSelection {
                    revision,
                    assignment_id: erpx_platform_shared_server::public::AssignmentId::new(assignment)?,
                    assignment_version,
                },
            );
            self.service
                .executive_evidence(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.action,
                    request.body,
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry,
    };
    use erpx_identity_access_server::public::HoldingOrigin;
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, PersistenceError, PoolLimits, connect_pool_lazy,
    };

    struct FixedClock(TimestampMillis);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            self.0
        }
    }

    struct NoSlugs;

    impl BusinessScopeSlugs for NoSlugs {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), BusinessError> {
            Ok((None, None))
        }
    }

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    fn policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: Vec::new(),
        }
    }

    fn service() -> BenefitsService<FixedClock> {
        let policy = policy();
        let registry = ConfiguredHoldingRegistry::new(
            &policy,
            vec![ConfiguredAccountHolding {
                holding_id: HoldingId::new("h001").unwrap(),
                slug: "acme".into(),
                write_binding: "HOLDING_H001_DB".into(),
                read_binding: "HOLDING_H001_READ_DB".into(),
                files_binding: "HOLDING_H001_FILES".into(),
            }],
        )
        .unwrap();
        let now = TimestampMillis::new(1_800_000_000_000);
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pool(),
                pool(),
                HoldingId::new("h001").unwrap(),
                policy,
                Arc::new(FixedClock(now)),
                Arc::new(registry),
            )
            .unwrap(),
        );
        BenefitsService::new(
            authorizer,
            BenefitsConfiguration::new(
                HoldingId::new("h001").unwrap(),
                CompanyId::new("company-1").unwrap(),
            ),
            Arc::new(FixedClock(now)),
        )
    }

    #[test]
    fn scope_error_requires_authorized_company_workspace() {
        let error = scope();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "BENEFITS_SCOPE_REQUIRED");
    }

    #[test]
    fn not_found_error_stays_not_found() {
        let error = not_found();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[test]
    fn unavailable_error_stays_benefits_unavailable() {
        let error = unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "BENEFITS_UNAVAILABLE");
    }

    #[test]
    fn business_error_passes_through_unchanged() {
        let error = business(PgTransactionError::Business(scope()));
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "BENEFITS_SCOPE_REQUIRED");
    }

    #[test]
    fn persistence_error_becomes_unavailable() {
        let error = business(PgTransactionError::Persistence(PersistenceError::new(
            "BENEFITS_TEST_PERSISTENCE",
        )));
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "BENEFITS_UNAVAILABLE");
    }

    #[test]
    fn executed_read_access_requires_records_read() {
        use erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement;
        let access = BenefitsService::<FixedClock>::access();
        assert!(matches!(
            &access.permission,
            WorkPermissionRequirement::Exact(permission) if permission == "records.read"
        ));
        assert_eq!(access.module.as_deref(), Some("benefits"));
        assert_eq!(access.destination, "benefits");
        assert!(access.api);
    }

    #[test]
    fn configuration_keeps_company_scope() {
        let configuration = BenefitsConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company-1").unwrap(),
        );
        assert_eq!(configuration.company().as_str(), "company-1");
    }

    #[tokio::test]
    async fn input_rejects_foreign_company_from_executed_read() {
        let service = service();
        let filter = service.input(|| {
            Ok(HoldingWorkspaceRequest {
                company_id: CompanyId::new("company-2").unwrap(),
                branch_slug: None,
                department_slug: None,
                expected: None,
                mutation: false,
            })
        });
        let error = filter().unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "BENEFITS_SCOPE_REQUIRED");
    }

    #[tokio::test]
    async fn input_forces_executed_read_to_non_mutation() {
        let service = service();
        let filter = service.input(|| {
            Ok(HoldingWorkspaceRequest {
                company_id: CompanyId::new("company-1").unwrap(),
                branch_slug: None,
                department_slug: None,
                expected: None,
                mutation: true,
            })
        });
        let request = filter().unwrap();
        assert!(!request.mutation);
        assert_eq!(request.company_id.as_str(), "company-1");
    }

    #[tokio::test]
    async fn backend_context_unknown_host_stays_not_found() {
        let backend = BenefitsBackend::new(
            Arc::new(policy()),
            Arc::new(NoSlugs),
            Arc::new(service()),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("host"),
            HeaderValue::from_static("unknown.example.test"),
        );
        let error = match backend.context(&headers) {
            Ok(_) => panic!("unknown host must stay not found"),
            Err(error) => error,
        };
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn people_snapshot_serves_worker_and_filtered_names() {
        let company = CompanyId::new("company-1").unwrap();
        let mut people = BenefitsPeopleSnapshot {
            worker: Some(BenefitsWorker {
                person_id: "person-1".into(),
                engagement_id: "engagement-1".into(),
            }),
            names: vec![
                ("person-1".into(), "One".into()),
                ("person-2".into(), "Two".into()),
            ],
        };
        let worker = people.worker(&company, "user-1").await.unwrap().unwrap();
        assert_eq!(worker.person_id, "person-1");
        assert_eq!(worker.engagement_id, "engagement-1");
        let names = people
            .employee_names(&company, &["person-2".to_owned()])
            .await
            .unwrap();
        assert_eq!(names, vec![("person-2".to_owned(), "Two".to_owned())]);
    }

    #[tokio::test]
    async fn entitlement_snapshot_passes_through_package_facts() {
        let company = CompanyId::new("company-1").unwrap();
        let mut entitlement = BenefitsEntitlementSnapshot(BenefitsEntitlement {
            enforced: true,
            history_allowed: true,
            new_work: false,
            settle_existing: true,
            revision: "revision-1".into(),
        });
        let read = entitlement.entitlement(company.as_str()).await.unwrap();
        assert!(read.enforced);
        assert!(read.history_allowed);
        assert!(!read.new_work);
        assert!(read.settle_existing);
        assert_eq!(read.revision, "revision-1");
    }
}
