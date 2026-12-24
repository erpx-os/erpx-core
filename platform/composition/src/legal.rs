use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::release_reviewers::PgSamePersonReader;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_legal_server::public::LegalTrustActor;
use erpx_legal_server::public::LegalTrustReceipt;
use erpx_legal_server::public::RustTrustMaterialInspector;
use erpx_legal_server::public::auxiliary::{
    AiHistoryPurchaseMode, LegalAuxiliaryActor, LegalAuxiliaryHttpBackend,
    LegalAuxiliaryHttpFuture, LegalAuxiliaryHttpRequest, LegalAuxiliaryRead,
    PgLegalAuxiliaryReads, read_auxiliary, resolve_ai_history_purchase_mode, visibility_for,
};
use erpx_legal_server::public::legal_read_plan::plan_legal_read;
use erpx_legal_server::public::record_policy::legal_kind_capability;
use erpx_legal_server::public::auxiliary::{LegalPurchaseControlsPort, PgLegalPurchaseControls};
use erpx_legal_server::public::auxiliary::{
    LegalRetentionActorFuture, LegalRetentionHttpBackend, LegalRetentionHttpCommandRequest,
    LegalRetentionHttpFuture, LegalRetentionHttpSessionRequest,
    execute_retention, legal_retention_business_error,
};
use erpx_legal_server::public::legal_ai_http::{
    LegalAiActorFuture, LegalAiHttpBackend, LegalAiHttpCommandRequest, LegalAiHttpFuture,
    LegalAiHttpSessionRequest, execute_ai, legal_ai_business_error,
};
use erpx_legal_server::public::legal_downloads::{
    LegalByteStore, LegalDownloadFuture, LegalDownloadHttpBackend, LegalDownloadHttpFuture,
    LegalDownloadHttpRequest, download_document, download_submission,
};
use erpx_legal_server::public::legal_features_http::{
    LegalFeaturesActorFuture, LegalFeaturesHttpBackend, LegalFeaturesHttpCommandRequest,
    LegalFeaturesHttpFuture, LegalFeaturesHttpSessionRequest, execute_features,
    legal_features_business_error,
};
use erpx_legal_server::public::legal_governance_http::{
    LegalGovernanceActorFuture, LegalGovernanceHttpBackend, LegalGovernanceHttpCommandRequest,
    LegalGovernanceHttpFuture, LegalGovernanceHttpSessionRequest, execute_governance,
    legal_governance_business_error,
};
use erpx_legal_server::public::legal_lawcorpus_http::{
    LegalLawCorpusActorFuture, LegalLawCorpusHttpBackend, LegalLawCorpusHttpCommandRequest,
    LegalLawCorpusHttpFuture, LegalLawCorpusHttpSessionRequest, execute_lawcorpus,
    legal_lawcorpus_business_error,
};
use erpx_legal_server::public::legal_records::{
    LegalCommandReply, LegalDetailReply, LegalHoldNotice, LegalHoldNotifier, LegalHttpBackend,
    LegalHttpCommandRequest, LegalHttpFuture, LegalHttpRead, LegalHttpReadReply,
    LegalHttpReadRequest, LegalIdentity, LegalRecordsActor, LegalRecordsPorts, LegalRegisterQuery,
    LegalRegisterReply, LegalRenderedContext, PgLegalFuture, PgLegalRecords, legal_command,
    legal_detail, legal_register, parse_detail_id,
};
use erpx_legal_server::public::legal_records_write_http::{
    LegalRecordsWriteActorFuture, LegalRecordsWriteHttpBackend,
    LegalRecordsWriteHttpCommandRequest, LegalRecordsWriteHttpFuture,
    LegalRecordsWriteHttpSessionRequest, execute_records_write, legal_records_write_business_error,
};
use erpx_legal_server::public::legal_references_http::{
    LegalReferenceTargetReader, LegalReferencesActorFuture, LegalReferencesHttpBackend,
    LegalReferencesHttpCommandRequest, LegalReferencesHttpFuture,
    LegalReferencesHttpSessionRequest, execute_references, legal_references_business_error,
};
use erpx_legal_server::public::legal_signing_http::{
    LegalSigningActorFuture, LegalSigningHttpBackend, LegalSigningHttpCommandRequest,
    LegalSigningHttpFuture, LegalSigningHttpSessionRequest,
    execute_signing_with_purchase_controls, legal_signing_business_error,
};
use erpx_legal_server::public::legal_uploads_http::{
    DocumentInspect, LegalUploadHttpCommand, LegalUploadStagingPorts,
    LegalUploadsActorFuture, LegalUploadsHttpBackend, LegalUploadsHttpCommandRequest,
    LegalUploadsHttpFuture, LegalUploadsHttpSessionRequest,
    execute_document_inspect_with_purchase_controls,
    execute_document_upload_with_purchase_controls,
    execute_executed_copy_upload_with_purchase_controls,
};
use erpx_legal_server::public::operations::{
    LegalOperationsAction, LegalOperationsActorFuture, LegalOperationsHttpBackend,
    LegalOperationsHttpCommandRequest, LegalOperationsHttpFuture,
    LegalOperationsHttpSessionRequest, execute_operations, execute_operations_write,
    execute_saved_view, legal_operations_business_error,
};
use erpx_legal_server::public::trust_http::{
    LegalTrustHttpBackend, LegalTrustHttpCommandRequest,
    LegalTrustHttpFuture, LegalTrustIdentityBridge, authorize_trust_actor,
    execute_legal_trust_command_with_owner_bridge,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    IdentifierSource, UserId,
};
use erpx_records_server::public::employee_request_save::{SaveEmployeeRequestInput, SaveItem};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandJson, PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput,
    WorkflowRequest,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::marker::PhantomData;
use std::sync::Arc;

use crate::records_command::{
    Ids, create_employee_request_draft_in_unit, lock_employee_request_sources, request_authority,
};

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LEGAL_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_UNAVAILABLE",
        "The Legal service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn selection(
    headers: &HeaderMap,
    branch: Option<String>,
    department: Option<String>,
    mutation: bool,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    let captured = CapturedHoldingMutation::capture(headers, branch, department);
    if mutation {
        captured.resolve()
    } else {
        captured.resolve_rendered_read()
    }
}

fn download_selection(
    headers: &HeaderMap,
    branch: Option<String>,
    department: Option<String>,
    company: CompanyId,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    CapturedHoldingMutation::capture(headers, branch, department).resolve_read(company)
}

#[derive(Clone, Copy)]
struct LegalSources {
    /// `finance.prepare` writes an employee-request draft in the Legal unit, so
    /// the Records source fences must be taken before the Account snapshot.
    records: bool,
}

impl HoldingWorkSourcePreparation for LegalSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if self.records {
                lock_employee_request_sources(c).await?;
            }
            Ok(())
        })
    }
}

/// Citation reads retain Legal and Files evidence in the same Holding unit.
/// Purchase and release authority must be composed separately before cutover.
#[derive(Clone, Copy)]
struct LegalAuxiliarySources {
    citation: bool,
}

impl HoldingWorkSourcePreparation for LegalAuxiliarySources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if self.citation {
                erpx_legal_server::public::auxiliary::lock_legal_citation_sources(c).await?;
                erpx_files_server::public::legal_citation_metadata::lock_legal_citation_metadata(c)
                    .await?;
            }
            Ok(())
        })
    }
}

#[derive(Clone)]
pub struct LegalConfiguration {
    holding: HoldingId,
    holding_slug: String,
    company: CompanyId,
}

impl LegalConfiguration {
    pub fn new(holding: HoldingId, holding_slug: String, company: CompanyId) -> Self {
        Self {
            holding,
            holding_slug,
            company,
        }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn legal_actor(
    current: &AuthorizedWorkContext,
    holding_slug: &str,
) -> Result<LegalRecordsActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(LegalRecordsActor {
        holding_id: current.holding_id().clone(),
        holding_slug: holding_slug.to_owned(),
        company_id: workspace.company_id.clone(),
        user_id: current.user_id().clone(),
        assignment_id: selected.assignment().id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        role: selected.assignment().role.clone(),
        permissions: current
            .command_iam_metadata()
            .permissions
            .iter()
            .cloned()
            .collect(),
        actor_json: {
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let scope_kind = if workspace.department_id.is_some() {
                "department"
            } else if workspace.branch_id.is_some() {
                "branch"
            } else {
                "holding"
            };
            serde_json::json!({
                "userId": current.user_id().as_str(),
                "name": "",
                "email": "",
                "assignmentId": assignment.id.as_str(),
                "role": assignment.role,
                "companyId": workspace.company_id.as_str(),
                "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
                "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
                "holdingId": current.holding_id().as_str(),
                "holdingSlug": holding_slug,
                "holdingName": "",
                "scope": if scope_kind == "department" {
                    serde_json::json!({"kind":"department","branchSlug":workspace.branch_slug,"departmentSlug":workspace.department_slug})
                } else if scope_kind == "branch" {
                    serde_json::json!({"kind":"branch","branchSlug":workspace.branch_slug})
                } else {
                    serde_json::json!({"kind":"holding"})
                },
                "assignmentScope": scope_kind,
                "inherited": false,
                "modules": current.modules(),
                "assignments": [],
                "workspaces": [],
                "iam": {"permissions": current.command_iam_metadata().permissions},
                "authority": {"revision": selected.revision(), "assignmentVersion": assignment.version, "sessionId": current.session_id().as_str()},
                "expiresAt": current.expires_at()
            })
            .to_string()
        },
    })
}

fn rendered_context(current: &AuthorizedWorkContext) -> LegalRenderedContext {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    LegalRenderedContext {
        user_id: current.user_id().as_str().to_owned(),
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        assignment_id: assignment.id.as_str().to_owned(),
        assignment_version: assignment.version,
        revision: selected.revision(),
        role: assignment.role.clone(),
        modules: current.modules().to_vec(),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
    }
}

struct LegalSamePerson;
impl LegalIdentity for LegalSamePerson {
    fn same_person<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        left: &'a str,
        right: &'a str,
        company: &'a CompanyId,
    ) -> PgLegalFuture<'a, bool> {
        Box::pin(async move {
            let left = UserId::new(left.to_owned()).map_err(PgTransactionError::Business)?;
            let right = UserId::new(right.to_owned()).map_err(PgTransactionError::Business)?;
            let mut reader = PgSamePersonReader::new(connection);
            reader.same_person(company, &left, &right).await
        })
    }
}

struct LegalHoldNotifierImpl;
impl LegalHoldNotifier for LegalHoldNotifierImpl {
    fn notify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        notices: &'a [LegalHoldNotice],
    ) -> PgLegalFuture<'a, ()> {
        Box::pin(async move {
            let facts = notices
                .iter()
                .map(
                    |notice| erpx_collaboration_server::public::legal_hold_notifications::LegalHoldNotificationFacts {
                        hold_id: notice.hold_id.clone(),
                        company_id: notice.company_id.clone(),
                        item_id: notice.item_id.clone(),
                        item_version: notice.item_version,
                        user_id: notice.user_id.clone(),
                        notified_at: notice.notified_at,
                        message: "A preservation notice requires acknowledgement".to_owned(),
                    },
                )
                .collect::<Vec<_>>();
            erpx_collaboration_server::public::legal_hold_notifications::stage_legal_hold_notifications(
                connection,
                &facts,
            )
            .await
        })
    }
}

pub struct LegalService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: LegalConfiguration,
    clock: Arc<C>,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
}

impl<C: Clock + Send + Sync + 'static> LegalService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        clock: Arc<C>,
    ) -> Self {
        let clock_dyn: Arc<dyn Clock + Send + Sync> = clock.clone();
        let purchase_controls = PgLegalPurchaseControls::with_current_catalogue(clock_dyn)
            .ok()
            .map(|controls| Arc::new(controls) as Arc<dyn LegalPurchaseControlsPort>);
        Self {
            authorizer,
            configuration,
            clock,
            purchase_controls,
        }
    }

    pub fn purchase_controls(&self) -> Option<Arc<dyn LegalPurchaseControlsPort>> {
        self.purchase_controls.clone()
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "legal.read".into(),
            module: Some("legal".into()),
            destination: "legal".into(),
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

    pub async fn register<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: LegalRegisterQuery,
    ) -> Result<LegalHttpReadReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let holding_slug = self.configuration.holding_slug.clone();
        let _clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                LegalSources { records: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let holding_slug = holding_slug.clone();
                    let query = query.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.read")?;
                        let actor = legal_actor(current, &holding_slug)?;
                        let mut ports = PgLegalRecords::new(connection, None, None);
                        let data = legal_register(&mut ports, &actor, query).await?;
                        Ok(LegalHttpReadReply::Register(Box::new(LegalRegisterReply {
                            data,
                            context: rendered_context(current),
                        })))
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
    ) -> Result<LegalHttpReadReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let holding_slug = self.configuration.holding_slug.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                LegalSources { records: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let holding_slug = holding_slug.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.read")?;
                        let actor = legal_actor(current, &holding_slug)?;
                        let mut ports = PgLegalRecords::new(connection, None, None);
                        let data = legal_detail(&mut ports, &actor, &id).await?;
                        Ok(LegalHttpReadReply::Detail(Box::new(LegalDetailReply {
                            data,
                            context: rendered_context(current),
                        })))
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
        body: Value,
        key: String,
        request_hash: String,
    ) -> Result<LegalCommandReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let holding_slug = self.configuration.holding_slug.clone();
        let clock = self.clock.clone();
        let finance = is_finance_prepare(&body);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.mutation_input(input),
                Self::access(),
                LegalSources { records: finance },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let holding_slug = holding_slug.clone();
                    let body = body.clone();
                    let key = key.clone();
                    let request_hash = request_hash.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.read")?;
                        let actor = legal_actor(current, &holding_slug)?;
                        let command_key =
                            CommandKey::new(key).map_err(PgTransactionError::Business)?;
                        let data = if is_finance_prepare(&body) {
                            prepare_finance_in_unit(
                                connection,
                                current,
                                &holding_slug,
                                &body,
                                &command_key,
                                clock.as_ref(),
                            )
                            .await?
                        } else {
                            let mut ports = PgLegalRecords::new(
                                connection,
                                Some(Arc::new(LegalSamePerson)),
                                Some(Arc::new(LegalHoldNotifierImpl)),
                            );
                            legal_command(&mut ports, &actor, &command_key, &request_hash, &body)
                                .await?
                        };
                        Ok(LegalCommandReply {
                            data,
                            context: rendered_context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn auxiliary<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        read: LegalAuxiliaryRead,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let purchase_controls = self.purchase_controls.clone();
        let citation = matches!(&read, LegalAuxiliaryRead::Citation { .. });
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                LegalAuxiliarySources { citation },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let purchase_controls = purchase_controls.clone();
                    let read = read.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let actor = LegalAuxiliaryActor {
                            user_id: current.user_id().clone(),
                            assignment_id: selected.assignment().id.clone(),
                            holding_id: current.holding_id().clone(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            role: selected.assignment().role.clone(),
                            permissions: current
                                .command_iam_metadata()
                                .permissions
                                .clone(),
                        };
                        let source = if let LegalAuxiliaryRead::Citation { id, as_of } = &read {
                            erpx_legal_server::public::auxiliary::validate_citation_ingress(
                                &actor,
                                id,
                                as_of.as_deref(),
                                clock.now().get(),
                            )?;
                            erpx_legal_server::public::auxiliary::inspect_legal_citation_source(
                                connection, &actor, id,
                            )
                            .await?
                        } else {
                            None
                        };
                        let files = if let Some(source) = &source {
                            let document = source.document();
                            Some(
                                erpx_files_server::public::legal_citation_metadata::inspect_legal_citation_metadata(
                                    connection,
                                    erpx_files_server::public::legal_citation_metadata::LegalCitationMetadataRequest {
                                        company: company.clone(),
                                        object_key: document.object_key.clone(),
                                        attachment_link_id: document.attachment_link_id.clone(),
                                        checksum: document.checksum.clone(),
                                    },
                                )
                                .await?,
                            )
                        } else {
                            None
                        };
                        let mut ports = PgLegalAuxiliaryReads::new(connection);
                        if let Some(controls) = &purchase_controls {
                            ports = ports.with_purchase_controls(controls.clone());
                        }
                        let data = read_auxiliary(&mut ports, &actor, read, clock.as_ref())
                            .await
                            .map_err(|error| match error {
                                erpx_legal_server::public::auxiliary::LegalAuxiliaryError::Business(error) => Error::Business(error),
                                erpx_legal_server::public::auxiliary::LegalAuxiliaryError::Persistence(error) => Error::Persistence(error),
                            })?;
                        if citation {
                            let audit = ports.take_citation_audit().await?;
                            drop(ports);
                            let source = source.ok_or_else(scope)?;
                            let files = files.ok_or_else(scope)?;
                            if !files.available() {
                                return Err(scope().into());
                            }
                            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                .execute(&mut *connection)
                                .await?;
                            source.require_current(connection).await?;
                            files.require_current(connection).await?;
                            audit.require_current(connection).await?;
                        }
                        Ok(data)
                    })
                },
            )
            .await
    }
}

// ---------------------------------------------------------------------------
// Native `finance.prepare` use case
// ---------------------------------------------------------------------------

fn invalid_finance(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn is_finance_prepare(body: &Value) -> bool {
    body.get("action").and_then(Value::as_str) == Some("finance.prepare")
}

struct FinancePrepareInput {
    id: String,
    expected_version: i64,
    summary: String,
    estimated_cost: String,
}

fn valid_estimated_cost(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.len() <= 12
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|digits| {
            (1..=2).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn parse_finance_prepare(body: &Value) -> Result<FinancePrepareInput, BusinessError> {
    let object = body.as_object().ok_or_else(|| {
        invalid_finance("LEGAL_ACTION_REQUIRED", "Choose a current Legal action.")
    })?;
    let id = object.get("id").and_then(Value::as_str).ok_or_else(|| {
        invalid_finance("LEGAL_RECORD_REQUIRED", "Choose a current Legal record.")
    })?;
    parse_detail_id(id)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|version| *version > 0)
        .ok_or_else(|| {
            invalid_finance(
                "LEGAL_VERSION_REQUIRED",
                "Refresh the Legal record before saving.",
            )
        })?;
    let summary = object
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| (3..=500).contains(&value.chars().count()))
        .ok_or_else(|| {
            invalid_finance(
                "LEGAL_FINANCE_SUMMARY",
                "Describe the permitted spending summary (3 to 500 characters).",
            )
        })?
        .to_owned();
    let estimated_cost = object
        .get("estimatedCost")
        .and_then(Value::as_str)
        .filter(|value| valid_estimated_cost(value))
        .ok_or_else(|| invalid_finance("LEGAL_FINANCE_COST", "Enter a bounded estimated cost."))?
        .to_owned();
    Ok(FinancePrepareInput {
        id: id.to_owned(),
        expected_version,
        summary,
        estimated_cost,
    })
}

fn finance_version(value: i64) -> Result<i32, BusinessError> {
    i32::try_from(value).map_err(|_| {
        invalid_finance(
            "LEGAL_VERSION_INVALID",
            "Refresh the Legal record before saving.",
        )
    })
}

fn transaction_required() -> Error {
    erpx_platform_runtime_server::public::postgres::PersistenceError::new(
        "LEGAL_FINANCE_TRANSACTION_REQUIRED",
    )
    .into()
}

fn membership_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "MEMBERSHIP_REQUIRED",
        "Current company membership is required.",
    )
    .into()
}

/// Outer `legal.finance.prepare` ledger: the typed result is prepared by the
/// use case; the ledger supplies its receipt, audit, outbox and replay.
struct FinancePrepareEffects {
    result: Value,
    next_version: i64,
}

impl PgOwnerCommandEffects for FinancePrepareEffects {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(transaction_required());
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        Ok(WorkflowOutput {
            version: self.next_version,
            result: CommandJson::from_serializable(&self.result)?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn retain(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }
}

/// `${key}:link` owner ledger: advance the counsel item and bind the Records
/// draft in the same connection as the outer command and the Records draft.
struct FinanceLinkEffects<'a> {
    item_id: &'a str,
    company: &'a str,
    actor_id: &'a str,
    expected_version: i64,
    next_version: i64,
    now: i64,
    request_id: &'a str,
    event_id: &'a str,
}

impl PgOwnerCommandEffects for FinanceLinkEffects<'_> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(transaction_required());
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        Ok(WorkflowOutput {
            version: self.next_version,
            result: CommandJson::from_serializable(&json!({
                "id": self.item_id,
                "version": self.next_version,
            }))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let changed = sqlx::query(
            "UPDATE legal_items SET version=$1,updated_at=$2 \
             WHERE id=$3 AND company_id=$4 AND version=$5",
        )
        .bind(finance_version(self.next_version)?)
        .bind(self.now)
        .bind(self.item_id)
        .bind(self.company)
        .bind(finance_version(self.expected_version)?)
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(invalid_finance(
                "LEGAL_VERSION_CONFLICT",
                "This record changed. Refresh before saving.",
            )
            .into());
        }
        let linked = sqlx::query(
            "UPDATE legal_counsel \
             SET data=jsonb_set(data,'{financeReference}',to_jsonb($2::text)) \
             WHERE item_id=$1",
        )
        .bind(self.item_id)
        .bind(self.request_id)
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if linked != 1 {
            return Err(invalid_finance(
                "LEGAL_SOURCE_INVALID",
                "The counsel source is unavailable.",
            )
            .into());
        }
        sqlx::query(
            "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) \
             VALUES($1,$2,'update',$3,'Prepared outside counsel spending',$4,$5)",
        )
        .bind(self.event_id)
        .bind(self.item_id)
        .bind(self.actor_id)
        .bind(finance_version(self.next_version)?)
        .bind(self.now)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let row: Option<(i32, Value)> = sqlx::query_as(
            "SELECT i.version,c.data FROM legal_items i \
             JOIN legal_counsel c ON c.item_id=i.id \
             WHERE i.id=$1 AND i.company_id=$2",
        )
        .bind(self.item_id)
        .bind(self.company)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((version, data)) = row else {
            return Err(invalid_finance("LEGAL_NOT_FOUND", "Legal record is unavailable.").into());
        };
        if version != finance_version(self.next_version)?
            || data.get("financeReference").and_then(Value::as_str) != Some(self.request_id)
        {
            return Err(invalid_finance(
                "LEGAL_SOURCE_CHANGED",
                "The Legal source changed during this command.",
            )
            .into());
        }
        Ok(())
    }
}

/// One serializable Legal unit: IAM item access, outer replay, the Records
/// draft, the counsel link and the outer receipt all share this connection.
async fn prepare_finance_in_unit<C: Clock + Sync>(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    holding_slug: &str,
    body: &Value,
    key: &CommandKey,
    clock: &C,
) -> Result<Value, Error> {
    let x = parse_finance_prepare(body)?;
    current.require_permission("legal.edit")?;
    let actor = legal_actor(current, holding_slug)?;
    let company = current.selection().workspace().company_id.clone();
    let source = {
        let mut ports = PgLegalRecords::new(connection, None, None);
        ports.source(&actor, &x.id).await?
    };
    // The retained Records writer required company membership before replay.
    if !erpx_support_server::public::service_teams::company_member(
        connection,
        company.as_str(),
        current.user_id().as_str(),
    )
    .await?
    {
        return Err(membership_required());
    }
    let outer = WorkflowRequest {
        key: key.as_str().to_owned(),
        operation: "legal.finance.prepare".into(),
        record_id: x.id.clone(),
        input: CommandJson::from_serializable(body)?,
    };
    {
        let mut ids = Ids;
        let mut authority = request_authority(current, &outer, clock);
        let mut noop = FinancePrepareEffects {
            result: json!({}),
            next_version: x.expected_version + 1,
        };
        let mut ledger =
            PgCommandLedger::new(company.clone(), connection, &mut authority, clock, &mut ids);
        if let Some(prior) = ledger.replay(&outer, &mut noop).await? {
            return serde_json::from_str(prior.result.as_str()).map_err(|_| unavailable().into());
        }
    }
    if source.item.kind != "counsel" || source.item.version != x.expected_version {
        return Err(
            invalid_finance("LEGAL_FINANCE_STALE", "Choose the current counsel record.").into(),
        );
    }
    if source.data.get("financeReference").is_some() {
        return Err(invalid_finance(
            "LEGAL_FINANCE_LINKED",
            "This counsel record already has a spending request.",
        )
        .into());
    }
    let input = SaveEmployeeRequestInput {
        kind: "purchase".into(),
        category: "finance".into(),
        title: "Outside counsel services".into(),
        description: x.summary.clone(),
        location: String::new(),
        impact: "normal".into(),
        branch_id: source.item.branch_id.clone(),
        department_id: source.item.department_id.clone(),
        needed_date: String::new(),
        currency: source.item.currency.clone(),
        items: vec![SaveItem {
            description: x.summary.clone(),
            quantity: "1".into(),
            unit: "each".into(),
            estimated_cost: x.estimated_cost.clone(),
        }],
        parent_request_id: None,
        expected_version: 1,
    };
    let purchase_key = CommandKey::new(format!("{}:purchase", key.as_str()))
        .map_err(PgTransactionError::Business)?;
    let mut draft_ids = Ids;
    let draft = create_employee_request_draft_in_unit(
        connection,
        current,
        clock,
        &mut draft_ids,
        None,
        input,
        &purchase_key,
    )
    .await?;
    let next_version = x.expected_version + 1;
    let now = clock.now().get();
    let event_id = Ids.next().as_str().to_owned();
    let mut data = source.data.clone();
    let object = data
        .as_object_mut()
        .ok_or_else(|| invalid_finance("LEGAL_SOURCE_INVALID", "The Legal source is invalid."))?;
    object.insert("financeReference".into(), json!(draft.id));
    let link_input = json!({
        "action": "update",
        "id": x.id,
        "expectedVersion": x.expected_version,
        "item": {
            "kind": source.item.kind,
            "title": source.item.title,
            "description": source.item.description,
            "classification": source.item.classification,
            "country": source.item.country,
            "jurisdiction": source.item.jurisdiction,
            "language": source.item.language,
            "currency": source.item.currency,
            "timezone": source.item.timezone,
            "priority": source.item.priority,
            "dueDate": source.item.due_date,
            "ownerId": source.item.owner_id,
            "data": data,
        },
    });
    let link_key =
        CommandKey::new(format!("{}:link", key.as_str())).map_err(PgTransactionError::Business)?;
    let link = WorkflowRequest {
        key: link_key.as_str().to_owned(),
        operation: "legal.update".into(),
        record_id: x.id.clone(),
        input: CommandJson::from_serializable(&link_input)?,
    };
    {
        let mut ids = Ids;
        let mut authority = request_authority(current, &link, clock);
        let mut effects = FinanceLinkEffects {
            item_id: &x.id,
            company: company.as_str(),
            actor_id: current.user_id().as_str(),
            expected_version: x.expected_version,
            next_version,
            now,
            request_id: &draft.id,
            event_id: &event_id,
        };
        let mut ledger =
            PgCommandLedger::new(company.clone(), connection, &mut authority, clock, &mut ids);
        ledger.execute(&link, &mut effects).await?;
    }
    let result = json!({
        "id": x.id,
        "version": next_version,
        "requestId": draft.id,
    });
    let mut ids = Ids;
    let mut authority = request_authority(current, &outer, clock);
    let mut effects = FinancePrepareEffects {
        result: result.clone(),
        next_version,
    };
    let mut ledger = PgCommandLedger::new(company, connection, &mut authority, clock, &mut ids);
    let outcome = ledger.execute(&outer, &mut effects).await?;
    serde_json::from_str(outcome.result.as_str()).map_err(|_| unavailable().into())
}

struct LegalTrustIdentity {
    company: CompanyId,
}

impl LegalTrustIdentity {
    async fn allowed(
        connection: &mut PgConnection,
        company: &CompanyId,
        user: &UserId,
        branch: Option<&erpx_platform_shared_server::public::RecordId>,
        department: Option<&erpx_platform_shared_server::public::RecordId>,
    ) -> Result<bool, PgTransactionError<BusinessError>> {
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM assignments a \
             WHERE a.company_id=$1 AND a.user_id=$2 AND a.revoked_at IS NULL \
             AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
             AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
             AND iam_role_allows(a.role,a.company_id,'legal.manage') \
             AND ((a.scope_kind='holding' AND $3::text IS NULL AND $4::text IS NULL) \
               OR (a.scope_kind='branch' AND a.scope_node_id=$3) \
               OR (a.scope_kind='department' AND a.scope_node_id=$4)))",
        )
        .bind(company.as_str())
        .bind(user.as_str())
        .bind(branch.map(|value| value.as_str()))
        .bind(department.map(|value| value.as_str()))
        .fetch_one(&mut *connection)
        .await
        .map_err(PgTransactionError::from)?;
        Ok(allowed)
    }
}

impl LegalTrustIdentityBridge for LegalTrustIdentity {
    async fn authorize_manage(
        &mut self,
        connection: &mut PgConnection,
        actor: &LegalTrustActor,
    ) -> Result<String, PgTransactionError<BusinessError>> {
        if !LegalTrustIdentity::allowed(
            connection,
            &self.company,
            &actor.user_id,
            actor.branch_id.as_ref(),
            actor.department_id.as_ref(),
        )
        .await?
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "LEGAL_TRUST_PERMISSION_REQUIRED",
                "Your selected role does not grant legal trust-material management.",
            )
            .into());
        }
        Ok("legal.manage".to_owned())
    }

    async fn revalidate_authority(
        &mut self,
        connection: &mut PgConnection,
        actor: &LegalTrustActor,
        _witness: &str,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        if LegalTrustIdentity::allowed(
            connection,
            &self.company,
            &actor.user_id,
            actor.branch_id.as_ref(),
            actor.department_id.as_ref(),
        )
        .await?
        {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Conflict,
                "LEGAL_TRUST_AUTHORITY_CHANGED",
                "Your legal authority changed. Reload and retry.",
            )
            .into())
        }
    }

    async fn same_person(
        &mut self,
        connection: &mut PgConnection,
        actor: &LegalTrustActor,
        other: &UserId,
    ) -> Result<bool, PgTransactionError<BusinessError>> {
        let mut reader = PgSamePersonReader::new(connection);
        reader
            .same_person(&self.company, &actor.user_id, other)
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> LegalService<C> {
    pub async fn trust_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: CommandKey,
        command: erpx_legal_server::public::LegalTrustCommand,
    ) -> Result<LegalTrustReceipt, Error>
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
                self.mutation_input(input),
                Self::trust_access(),
                LegalSources { records: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.manage")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let actor = LegalTrustActor {
                            holding_id: current.holding_id().clone(),
                            company_id: workspace.company_id.clone(),
                            user_id: current.user_id().clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                        };
                        authorize_trust_actor(&actor)?;
                        let identity = LegalTrustIdentity {
                            company: workspace.company_id.clone(),
                        };
                        let inspector = RustTrustMaterialInspector;
                        let assignment = selected.assignment().id.clone();
                        let receipt = execute_legal_trust_command_with_owner_bridge(
                            connection,
                            &actor,
                            &assignment,
                            &key,
                            &command,
                            &inspector,
                            clock.as_ref(),
                            identity,
                        )
                        .await?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }

    fn trust_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "legal.manage".into(),
            module: Some("legal".into()),
            destination: "legal".into(),
            api: true,
        }
    }

    fn mutation_input<Input>(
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
}

pub struct LegalRetentionBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: LegalConfiguration,
    marker: PhantomData<C>,
}

impl<C: Clock + Send + Sync + 'static> LegalRetentionBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        _clock: Arc<C>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            configuration,
            marker: PhantomData,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> LegalRetentionHttpBackend for LegalRetentionBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalRetentionHttpSessionRequest<'a>,
    ) -> LegalRetentionActorFuture<'a> {
        Box::pin(async move {
            resolve_legal_auxiliary_actor(
                &self.policy,
                &self.scopes,
                &self.authorizer,
                &self.configuration,
                request.host,
                request.headers,
            )
            .await
        })
    }

    fn command<'a>(
        &'a self,
        request: LegalRetentionHttpCommandRequest<'a>,
    ) -> LegalRetentionHttpFuture<'a> {
        Box::pin(async move {
            execute_retention(
                request.pool,
                request.actor,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
            )
            .await
            .map_err(legal_retention_business_error)
        })
    }
}

async fn resolve_legal_auxiliary_actor(
    policy: &AccountPolicy,
    scopes: &Arc<dyn BusinessScopeSlugs>,
    authorizer: &HoldingWorkAuthorizer,
    configuration: &LegalConfiguration,
    host: &str,
    headers: &HeaderMap,
) -> Result<LegalAuxiliaryActor, BusinessError> {
    let inbound = parse_inbound_account_request(policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found());
    }
    let (branch, department) = scopes.slugs(headers)?;
    let selection = selection(headers, branch, department, true)?;
    let holding = configuration.holding.clone();
    let company = configuration.company.clone();
    authorizer
        .execute_with_sources_deferred(
            host,
            inbound.into_proof(),
            move || Ok(selection),
            WorkAuthorizationRequest {
                permission: "legal.read".into(),
                module: Some("legal".into()),
                destination: "legal".into(),
                api: true,
            },
            LegalSources { records: false },
            move |_, current| {
                let holding = holding.clone();
                let company = company.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(scope().into());
                    }
                    let selected = current.selection();
                    let workspace = selected.workspace();
                    Ok(LegalAuxiliaryActor {
                        user_id: current.user_id().clone(),
                        assignment_id: selected.assignment().id.clone(),
                        holding_id: current.holding_id().clone(),
                        company_id: workspace.company_id.clone(),
                        branch_id: workspace.branch_id.clone(),
                        department_id: workspace.department_id.clone(),
                        role: selected.assignment().role.clone(),
                        permissions: current.command_iam_metadata().permissions.clone(),
                    })
                })
            },
        )
        .await
        .map_err(business)
}

fn signing_scheduled_predicate() -> String {
    erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
        "i.company_id",
        "legal",
    )
}

/// One backend struct serves every bind-ready command family; only the
/// trait `command` delegation differs (template LegalRetentionBackend).
pub struct LegalFamilyBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: LegalConfiguration,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
    marker: PhantomData<C>,
}

impl<C: Clock + Send + Sync + 'static> LegalFamilyBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        _clock: Arc<C>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            configuration,
            purchase_controls: None,
            marker: PhantomData,
        }
    }

    pub fn with_purchase_controls(
        mut self,
        controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
    ) -> Self {
        self.purchase_controls = controls;
        self
    }

    async fn resolve(
        &self,
        host: &str,
        headers: &HeaderMap,
    ) -> Result<LegalAuxiliaryActor, BusinessError> {
        resolve_legal_auxiliary_actor(
            &self.policy,
            &self.scopes,
            &self.authorizer,
            &self.configuration,
            host,
            headers,
        )
        .await
    }
}

impl<C: Clock + Send + Sync + 'static> LegalFeaturesHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalFeaturesHttpSessionRequest<'a>,
    ) -> LegalFeaturesActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(
        &'a self,
        request: LegalFeaturesHttpCommandRequest<'a>,
    ) -> LegalFeaturesHttpFuture<'a> {
        Box::pin(async move {
            execute_features(
                request.pool,
                request.actor,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
            )
            .await
            .map_err(legal_features_business_error)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalGovernanceHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalGovernanceHttpSessionRequest<'a>,
    ) -> LegalGovernanceActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(
        &'a self,
        request: LegalGovernanceHttpCommandRequest<'a>,
    ) -> LegalGovernanceHttpFuture<'a> {
        Box::pin(async move {
            execute_governance(
                request.pool,
                request.actor,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
            )
            .await
            .map_err(legal_governance_business_error)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalLawCorpusHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalLawCorpusHttpSessionRequest<'a>,
    ) -> LegalLawCorpusActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(
        &'a self,
        request: LegalLawCorpusHttpCommandRequest<'a>,
    ) -> LegalLawCorpusHttpFuture<'a> {
        Box::pin(async move {
            execute_lawcorpus(
                request.pool,
                request.actor,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
            )
            .await
            .map_err(legal_lawcorpus_business_error)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalSigningHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalSigningHttpSessionRequest<'a>,
    ) -> LegalSigningActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(
        &'a self,
        request: LegalSigningHttpCommandRequest<'a>,
    ) -> LegalSigningHttpFuture<'a> {
        Box::pin(async move {
            execute_signing_with_purchase_controls(
                request.pool,
                request.actor,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
                self.purchase_controls.clone(),
                Some(signing_scheduled_predicate()),
            )
            .await
            .map_err(legal_signing_business_error)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalAiHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalAiHttpSessionRequest<'a>,
    ) -> LegalAiActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(&'a self, request: LegalAiHttpCommandRequest<'a>) -> LegalAiHttpFuture<'a> {
        Box::pin(async move {
            execute_ai(
                request.pool,
                request.actor,
                request.holding_slug,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
            )
            .await
            .map_err(legal_ai_business_error)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalRecordsWriteHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalRecordsWriteHttpSessionRequest<'a>,
    ) -> LegalRecordsWriteActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(
        &'a self,
        request: LegalRecordsWriteHttpCommandRequest<'a>,
    ) -> LegalRecordsWriteHttpFuture<'a> {
        Box::pin(async move {
            execute_records_write(
                request.pool,
                request.actor,
                request.holding_slug,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
                Some(Arc::new(LegalHoldNotifierImpl)),
            )
            .await
            .map_err(legal_records_write_business_error)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalOperationsHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalOperationsHttpSessionRequest<'a>,
    ) -> LegalOperationsActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(
        &'a self,
        request: LegalOperationsHttpCommandRequest<'a>,
    ) -> LegalOperationsHttpFuture<'a> {
        Box::pin(async move {
            let result = match request.action {
                LegalOperationsAction::ViewSave => {
                    execute_saved_view(
                        request.pool,
                        request.actor,
                        request.key,
                        request.request_hash,
                        request.raw,
                        request.now,
                    )
                    .await
                }
                LegalOperationsAction::ImportPreview => {
                    execute_operations(
                        request.pool,
                        request.actor,
                        request.key,
                        request.request_hash,
                        request.raw,
                        request.now,
                    )
                    .await
                }
                _ => {
                    execute_operations_write(
                        request.pool,
                        request.actor,
                        request.holding_slug,
                        request.key,
                        request.request_hash,
                        request.raw,
                        request.now,
                    )
                    .await
                }
            };
            result.map_err(legal_operations_business_error)
        })
    }
}

fn purchase_history_allowed(controls: &Value, capability: &str) -> bool {
    controls
        .get(capability)
        .and_then(|value| value.get("history"))
        .and_then(Value::as_bool)
        == Some(true)
}

fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This Legal source requires its purchased capability or retained history.",
    )
}

fn feature_coming_soon() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FEATURE_COMING_SOON",
        "Legal is unavailable for this Company.",
    )
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn holding_manager(actor: &LegalAuxiliaryActor) -> bool {
    actor.branch_id.is_none()
        && actor.department_id.is_none()
        && actor.can("legal.manage")
}

async fn legal_item_released(
    connection: &mut PgConnection,
    actor: &LegalAuxiliaryActor,
    item_id: &str,
) -> Result<bool, BusinessError> {
    let kind = if holding_manager(actor) {
        "legal_rd_purchase_released_item_holding_manager"
    } else {
        "legal_rd_purchase_released_item"
    };
    let values = vec![
        Value::String(item_id.to_owned()),
        Value::String(actor.company_id.as_str().to_owned()),
        Value::String(signing_scheduled_predicate()),
    ];
    let planned = plan_legal_read(kind, &values).map_err(|_| unavailable())?;
    let sql = numbered(&planned.sql);
    let mut query = sqlx::query_scalar::<_, i32>(AssertSqlSafe(sql.as_str()));
    for value in &planned.values {
        query = match value {
            Value::String(text_value) => query.bind(text_value.as_str()),
            Value::Null => query.bind(None::<&str>),
            _ => return Err(unavailable()),
        };
    }
    Ok(query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .is_some())
}

/// References target reader: commerce orders require `commerce.read` and
/// the actor branch/department scope. Person, expense and employee-request
/// targets return `None` (fail-closed per kind) until their deep owner
/// visibility reads are replicated — waiver W-REFERENCES at family close.
pub struct LegalReferenceTargetReaderImpl;

impl LegalReferenceTargetReader for LegalReferenceTargetReaderImpl {
    fn target<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a LegalAuxiliaryActor,
        kind: erpx_legal_server::public::legal_references_http::LegalReferenceKind,
        id: &'a str,
    ) -> erpx_legal_server::public::legal_references_http::ReferencesFuture<
        'a,
        Option<erpx_legal_server::public::legal_references_http::ReferenceTargetRow>,
    > {
        Box::pin(async move {
            use sqlx::Row;
            match kind {
                erpx_legal_server::public::legal_references_http::LegalReferenceKind::CommerceOrder => {
                    if !actor.can("commerce.read") {
                        return Ok(None);
                    }
                    let row = sqlx::query(
                        "SELECT number::text AS order_number, version FROM commerce_orders WHERE id::text=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$3) AND ($4::text IS NULL OR department_id=$4)",
                    )
                    .bind(id)
                    .bind(actor.company_id.as_str())
                    .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                    .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                    .fetch_optional(&mut *connection)
                    .await
                    ?;
                    Ok(row.map(|row| {
                        erpx_legal_server::public::legal_references_http::ReferenceTargetRow {
                            title: None,
                            legal_name: None,
                            order_number: row.try_get("order_number").ok(),
                            version: row.try_get("version").ok(),
                        }
                    }))
                }
                erpx_legal_server::public::legal_references_http::LegalReferenceKind::EmployeeRequest
                | erpx_legal_server::public::legal_references_http::LegalReferenceKind::Person
                | erpx_legal_server::public::legal_references_http::LegalReferenceKind::Expense => Ok(None),
            }
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalReferencesHttpBackend for LegalFamilyBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalReferencesHttpSessionRequest<'a>,
    ) -> LegalReferencesActorFuture<'a> {
        Box::pin(async move { self.resolve(request.host, request.headers).await })
    }

    fn command<'a>(
        &'a self,
        request: LegalReferencesHttpCommandRequest<'a>,
    ) -> LegalReferencesHttpFuture<'a> {
        Box::pin(async move {
            let mode = resolve_ai_history_purchase_mode(
                std::env::var("ERPX_LEGAL_PACKAGE_ENFORCEMENT")
                    .ok()
                    .as_deref(),
                std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
            )
            .map_err(|_| unavailable())?;
            if mode != AiHistoryPurchaseMode::Disabled {
                let controls = self.purchase_controls.clone().ok_or_else(unavailable)?;
                let mut connection = request
                    .pool
                    .raw()
                    .acquire()
                    .await
                    .map_err(|_| unavailable())?;
                let sql = format!(
                    "SELECT i.kind::text FROM legal_items i WHERE i.id=$5 AND {}",
                    visibility_for(request.actor, "i")
                );
                let kind = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str()))
                    .bind(request.actor.company_id.as_str())
                    .bind(request.actor.branch_id.as_ref().map(|value| value.as_str()))
                    .bind(
                        request
                            .actor
                            .department_id
                            .as_ref()
                            .map(|value| value.as_str()),
                    )
                    .bind(request.actor.user_id.as_str())
                    .bind(request.input.id.as_str())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                if let Some(kind) = kind {
                    let capability =
                        legal_kind_capability(&kind).map_err(|_| unavailable())?;
                    let values = controls
                        .controls(&mut *connection, request.actor)
                        .await
                        .map_err(business)?;
                    if !purchase_history_allowed(&values, capability) {
                        return Err(package_required());
                    }
                    if mode == AiHistoryPurchaseMode::Enforced
                        && !legal_item_released(
                            &mut *connection,
                            request.actor,
                            request.input.id.as_str(),
                        )
                        .await?
                    {
                        return Err(feature_coming_soon());
                    }
                }
            }
            execute_references(
                request.pool,
                request.actor,
                request.key,
                request.request_hash,
                request.raw,
                request.now,
                Some(Arc::new(LegalReferenceTargetReaderImpl)),
            )
            .await
            .map_err(legal_references_business_error)
        })
    }
}

/// Legal uploads backend. Staging is the fail-closed ports until the
/// Files generic-upload staging impl lands (waiver W-UPLOAD-STAGING);
/// inspect never stages and works. Purchase controls wire through when
/// the PDA fill supplies them.
pub struct LegalUploadsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: LegalConfiguration,
    staging: Arc<dyn LegalUploadStagingPorts>,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
    marker: PhantomData<C>,
}

impl<C: Clock + Send + Sync + 'static> LegalUploadsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        _clock: Arc<C>,
        staging: Arc<dyn LegalUploadStagingPorts>,
        purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            configuration,
            staging,
            purchase_controls,
            marker: PhantomData,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> LegalUploadsHttpBackend for LegalUploadsBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalUploadsHttpSessionRequest<'a>,
    ) -> LegalUploadsActorFuture<'a> {
        Box::pin(async move {
            resolve_legal_auxiliary_actor(
                &self.policy,
                &self.scopes,
                &self.authorizer,
                &self.configuration,
                request.host,
                request.headers,
            )
            .await
        })
    }

    fn command<'a>(
        &'a self,
        request: LegalUploadsHttpCommandRequest<'a>,
    ) -> LegalUploadsHttpFuture<'a> {
        Box::pin(async move {

            match request.command {
                LegalUploadHttpCommand::Document {
                    id,
                    expected_version,
                    name,
                    media_type,
                    bytes,
                } => {
                    execute_document_upload_with_purchase_controls(
                        request.pool,
                        self.staging.clone(),
                        request.actor,
                        request.holding_slug,
                        request.key,
                        id,
                        *expected_version,
                        name,
                        media_type,
                        bytes,
                        request.now,
                        self.purchase_controls.clone(),
                    )
                    .await
                }
                LegalUploadHttpCommand::ExecutedCopy {
                    id,
                    expected_version,
                    metadata,
                    name,
                    media_type,
                    bytes,
                } => {
                    execute_executed_copy_upload_with_purchase_controls(
                        request.pool,
                        self.staging.clone(),
                        request.actor,
                        request.holding_slug,
                        request.key,
                        id,
                        *expected_version,
                        metadata,
                        name,
                        media_type,
                        bytes,
                        request.now,
                        self.purchase_controls.clone(),
                    )
                    .await
                }
                LegalUploadHttpCommand::Inspect { document_id, kind } => {
                    execute_document_inspect_with_purchase_controls(DocumentInspect {
                        pool: request.pool,
                        actor: request.actor,
                        holding_slug: request.holding_slug,
                        key: request.key,
                        document_id,
                        kind,
                        now: request.now,
                        purchase_controls: self.purchase_controls.clone(),
                    })
                    .await
                }
            }
        })
    }
}

/// Verified byte store over the Holding original store (portal precedent).
pub struct FilesLegalByteStore(Arc<crate::files_object_store::HoldingOriginalStore>);

impl FilesLegalByteStore {
    #[cfg(feature = "private-field-api")]
    pub(crate) fn new(store: Arc<crate::files_object_store::HoldingOriginalStore>) -> Self {
        Self(store)
    }
}

impl LegalByteStore for FilesLegalByteStore {
    fn read_verified<'a>(
        &'a self,
        key: &'a str,
        size: usize,
        checksum: &'a str,
        limit: usize,
    ) -> LegalDownloadFuture<'a, Vec<u8>> {
        use erpx_files_server::public::canonical_original::OriginalByteStore as _;
        Box::pin(async move {
            self.0
                .read_verified(key, size, checksum, limit)
                .await
                .map_err(PgTransactionError::from)
        })
    }
}

/// Downloads backend: resolves the current session itself, then runs the
/// owner download use cases over `PgLegalRecords` + the verified store.
pub struct LegalDownloadsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: LegalConfiguration,
    store: Arc<dyn LegalByteStore>,
    marker: PhantomData<C>,
}

impl<C: Clock + Send + Sync + 'static> LegalDownloadsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        _clock: Arc<C>,
        store: Arc<dyn LegalByteStore>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            configuration,
            store,
            marker: PhantomData,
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
        let selection = download_selection(
            headers,
            branch,
            department,
            self.configuration.company().clone(),
        )?;
        Ok((inbound.into_proof(), selection))
    }

    async fn run(
        &self,
        host: &str,
        headers: &HeaderMap,
        holding_slug: &str,
        id: &str,
        format: Option<&str>,
        submission: bool,
    ) -> Result<erpx_legal_server::public::legal_downloads::LegalDownloadBytes, BusinessError> {
        let (proof, selection) = self.context(headers)?;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let holding_slug = holding_slug.to_owned();
        let id = id.to_owned();
        let format = format.map(str::to_owned);
        let store = self.store.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || Ok(selection),
                WorkAuthorizationRequest {
                    permission: "legal.read".into(),
                    module: Some("legal".into()),
                    destination: "legal".into(),
                    api: true,
                },
                LegalSources { records: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let holding_slug = holding_slug.clone();
                    let id = id.clone();
                    let format = format.clone();
                    let store = store.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.read")?;
                        let actor = legal_actor(current, &holding_slug)?;
                        let mut ports = PgLegalRecords::new(connection, None, None);
                        if submission {
                            download_submission(&mut ports, &actor, &id, store.as_ref())
                                .await} else {
                            download_document(
                                &mut ports,
                                &actor,
                                &id,
                                format.as_deref(),
                                store.as_ref(),
                            )
                            .await}
                    })
                },
            )
            .await
            .map_err(business)
    }
}

impl<C: Clock + Send + Sync + 'static> LegalDownloadHttpBackend for LegalDownloadsBackend<C> {
    fn document<'a>(
        &'a self,
        request: LegalDownloadHttpRequest<'a>,
    ) -> LegalDownloadHttpFuture<'a> {
        Box::pin(async move {
            self.run(
                request.host,
                request.headers,
                request.holding_slug,
                request.id,
                request.format,
                false,
            )
            .await
        })
    }

    fn submission<'a>(
        &'a self,
        request: LegalDownloadHttpRequest<'a>,
    ) -> LegalDownloadHttpFuture<'a> {
        Box::pin(async move {
            self.run(
                request.host,
                request.headers,
                request.holding_slug,
                request.id,
                None,
                true,
            )
            .await
        })
    }
}

pub struct LegalBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<LegalService<C>>,
}

impl<C: Clock + Send + Sync + 'static> LegalBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<LegalService<C>>,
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
        mutation: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let selection = selection(headers, branch, department, mutation)?;
        Ok((inbound.into_proof(), selection))
    }
}

impl<C: Clock + Send + Sync + 'static> LegalTrustHttpBackend for LegalBackend<C> {
    fn command<'a>(
        &'a self,
        request: LegalTrustHttpCommandRequest<'a>,
    ) -> LegalTrustHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, true)?;
            self.service
                .trust_command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.key.clone(),
                    request.command.clone(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalAuxiliaryHttpBackend for LegalBackend<C> {
    fn read<'a>(&'a self, request: LegalAuxiliaryHttpRequest<'a>) -> LegalAuxiliaryHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            self.service
                .auxiliary(request.host, proof, move || Ok(selection), request.read)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalHttpBackend for LegalBackend<C> {
    fn read<'a>(
        &'a self,
        request: LegalHttpReadRequest<'a>,
    ) -> LegalHttpFuture<'a, LegalHttpReadReply> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            match request.read {
                LegalHttpRead::Register(query) => self
                    .service
                    .register(request.host, proof, move || Ok(selection), query.clone())
                    .await
                    .map_err(business),
                LegalHttpRead::Detail(id) => self
                    .service
                    .detail(request.host, proof, move || Ok(selection), id)
                    .await
                    .map_err(business),
            }
        })
    }

    fn command<'a>(
        &'a self,
        request: LegalHttpCommandRequest<'a>,
    ) -> LegalHttpFuture<'a, LegalCommandReply> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, true)?;
            let body = request.body.clone();
            let key = request.key.to_owned();
            let request_hash = request.request_hash.to_owned();
            self.service
                .command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    body,
                    key,
                    request_hash,
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn stamped(company: &str, revision: &str, version: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", revision),
            ("x-erpx-context-assignment-version", version),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn slugs() -> (Option<String>, Option<String>) {
        (Some("branch-a".to_owned()), Some("dept-a".to_owned()))
    }

    fn changed(error: &BusinessError) {
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn mutation_selection_requires_complete_canonical_stamps() {
        let (branch, department) = slugs();
        let done = selection(&stamped("company-1", "7", "3"), branch, department, true).unwrap();
        assert!(done.mutation);
        assert_eq!(done.company_id.as_str(), "company-1");
        assert_eq!(done.branch_slug.as_deref(), Some("branch-a"));
        assert_eq!(done.department_slug.as_deref(), Some("dept-a"));
        let expected = done.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_id.as_str(), "assignment-1");
        assert_eq!(expected.assignment_version, 3);
        let (branch, department) = slugs();
        changed(&selection(&HeaderMap::new(), branch, department, true).unwrap_err());
        let mut partial = HeaderMap::new();
        partial.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_str("company-1").unwrap(),
        );
        let (branch, department) = slugs();
        changed(&selection(&partial, branch, department, true).unwrap_err());
        let (branch, department) = slugs();
        changed(
            &selection(&stamped("company-1", "007", "3"), branch, department, true).unwrap_err(),
        );
        let mut duplicate = stamped("company-1", "7", "3");
        duplicate.append(
            HeaderName::from_static("x-erpx-context-assignment"),
            HeaderValue::from_str("assignment-2").unwrap(),
        );
        let (branch, department) = slugs();
        changed(&selection(&duplicate, branch, department, true).unwrap_err());
    }

    #[test]
    fn rendered_selection_requires_complete_stamps_without_mutation() {
        let (branch, department) = slugs();
        let done = selection(&stamped("company-1", "7", "3"), branch, department, false).unwrap();
        assert!(!done.mutation);
        assert_eq!(done.expected.unwrap().revision, 7);
        let (branch, department) = slugs();
        changed(&selection(&HeaderMap::new(), branch, department, false).unwrap_err());
    }

    #[test]
    fn download_selection_keeps_anchor_reads_and_rejects_forged_stamps() {
        let company = CompanyId::new("company-1").unwrap();
        let (branch, department) = slugs();
        let bare =
            download_selection(&HeaderMap::new(), branch, department, company.clone()).unwrap();
        assert!(!bare.mutation);
        assert!(bare.expected.is_none());
        assert_eq!(bare.company_id.as_str(), "company-1");
        let (branch, department) = slugs();
        let done = download_selection(
            &stamped("company-1", "7", "3"),
            branch,
            department,
            company.clone(),
        )
        .unwrap();
        assert!(!done.mutation);
        assert_eq!(done.expected.unwrap().assignment_version, 3);
        let (branch, department) = slugs();
        changed(
            &download_selection(
                &stamped("other-company", "7", "3"),
                branch,
                department,
                company.clone(),
            )
            .unwrap_err(),
        );
        let mut partial = HeaderMap::new();
        partial.insert(
            HeaderName::from_static("x-erpx-context-revision"),
            HeaderValue::from_str("7").unwrap(),
        );
        let (branch, department) = slugs();
        changed(&download_selection(&partial, branch, department, company).unwrap_err());
    }

    #[test]
    fn signing_scheduled_predicate_plans_released_item_kinds() {
        let predicate = signing_scheduled_predicate();
        for kind in [
            "legal_rd_purchase_released_item",
            "legal_rd_purchase_released_item_holding_manager",
        ] {
            let planned = erpx_legal_server::public::legal_read_plan::plan_legal_read(
                kind,
                &[
                    Value::String("item-1".to_owned()),
                    Value::String("company-1".to_owned()),
                    Value::String(predicate.clone()),
                ],
            )
            .unwrap();
            assert_eq!(planned.values.len(), 2, "{kind}");
            assert!(!planned.sql.contains("__SCHED__"), "{kind}");
        }
    }

    #[test]
    fn purchase_history_requires_exact_capability_history() {
        let controls = json!({
            "legal.matters": {"history": true},
            "legal.contracts": {"history": false},
        });
        assert!(purchase_history_allowed(&controls, "legal.matters"));
        assert!(!purchase_history_allowed(&controls, "legal.contracts"));
        assert!(!purchase_history_allowed(&controls, "legal.access"));
        assert!(!purchase_history_allowed(&json!({}), "legal.matters"));
        assert!(!purchase_history_allowed(
            &json!({"legal.matters": {"history": "yes"}}),
            "legal.matters"
        ));
    }

    #[test]
    fn purchase_gate_denial_is_package_required() {
        let error = package_required();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }

    #[test]
    fn feature_gate_denial_is_feature_coming_soon() {
        let error = feature_coming_soon();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FEATURE_COMING_SOON");
    }

    #[test]
    fn numbered_renumbers_every_placeholder() {
        assert_eq!(numbered("a=? AND b=?"), "a=$1 AND b=$2");
        assert_eq!(numbered("no binds"), "no binds");
    }

    #[test]
    fn reference_purchase_capability_follows_item_kind() {
        assert_eq!(
            legal_kind_capability("matter").unwrap(),
            "legal.matters"
        );
        assert_eq!(
            legal_kind_capability("contract").unwrap(),
            "legal.contracts"
        );
        assert_eq!(
            legal_kind_capability("obligation").unwrap(),
            "legal.obligations"
        );
        assert!(legal_kind_capability("unknown").is_err());
    }
}
