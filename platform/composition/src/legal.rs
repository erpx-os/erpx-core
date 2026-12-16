use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::release_reviewers::PgSamePersonReader;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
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
    LegalAuxiliaryActor, LegalAuxiliaryFuture, LegalAuxiliaryHttpBackend,
    LegalAuxiliaryHttpFuture, LegalAuxiliaryHttpRequest,
    LegalAuxiliaryHttpTarget, LegalAuxiliaryRead, LegalPurchaseControlsPort,
    PgLegalAuxiliaryReads, read_auxiliary,
};
use crate::records::package_mode;
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};

/// TS `capabilities` (`adapters/purchases.ts:27`), in TS order.
const LEGAL_PURCHASE_CAPABILITIES: [&str; 5] = [
    "legal.contracts",
    "legal.documents",
    "legal.matters",
    "legal.obligations",
    "legal.access",
];

/// Commercial purchase-controls derivation for the owner auxiliary reads.
/// The binding site samples one `now` per Holding unit from the service
/// clock; the company comes from the already-authorized actor.
struct LegalPurchaseControls {
    now: TimestampMillis,
}

impl LegalPurchaseControlsPort for LegalPurchaseControls {
    fn controls<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a LegalAuxiliaryActor,
    ) -> LegalAuxiliaryFuture<'a, Value> {
        Box::pin(async move {
            let mode = package_mode("ERPX_LEGAL_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            // Unreachable under the owner gate (disabled mode never calls
            // this port); fail closed if a future mode pin diverges.
            if mode == PackageEnforcementMode::Disabled {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_PURCHASES_UNAVAILABLE",
                    "Legal purchase controls are unavailable in this runtime.",
                )
                .into());
            }
            let catalogue = current_package_catalogue().map_err(PgTransactionError::Business)?;
            let mut reader =
                PgCapabilityDecisionReader::new(actor.company_id.clone(), connection, &catalogue);
            let mut controls = serde_json::Map::with_capacity(LEGAL_PURCHASE_CAPABILITIES.len());
            for capability in LEGAL_PURCHASE_CAPABILITIES {
                let access = reader.access(capability, mode, self.now).await?;
                controls.insert(
                    capability.to_owned(),
                    json!({
                        "newWork": access.new_work,
                        "settleExisting": access.settle_existing,
                        "history": access.history,
                        "revision": access.revision,
                    }),
                );
            }
            Ok(Value::Object(controls))
        })
    }
}

// ---------------------------------------------------------------------------
// Binding lines: replace HEAD `platform/composition/src/legal.rs:628`
//   let mut ports = PgLegalAuxiliaryReads::new(connection);
// inside `LegalService::auxiliary` (the `clock` clone captured at HEAD
// line 574 is in scope) with:
//

use erpx_legal_server::public::auxiliary::{
    LegalRetentionActorFuture, LegalRetentionHttpBackend, LegalRetentionHttpCommandRequest,
    LegalRetentionHttpFuture, LegalRetentionHttpSessionRequest, LegalRetentionHttpTarget,
    execute_retention, legal_retention_business_error,
};
use erpx_legal_server::public::operations::{
    LegalOperationsAction, LegalOperationsActorFuture, LegalOperationsHttpBackend,
    LegalOperationsHttpCommandRequest, LegalOperationsHttpFuture,
    LegalOperationsHttpSessionRequest, execute_operations, execute_operations_write,
    legal_operations_business_error,
};

use erpx_legal_server::public::legal_records::{
    LegalCommandReply, LegalDetailReply, LegalExportReply, LegalHoldNotice, LegalHoldNotifier,
    LegalHttpBackend, LegalHttpCommandRequest, LegalHttpFuture, LegalHttpRead, LegalHttpReadReply,
    LegalHttpReadRequest, LegalIdentity, LegalRecordsActor, LegalRecordsPorts, LegalRegisterQuery,
    LegalRegisterReply, LegalRenderedContext, PgLegalFuture, PgLegalRecords, legal_command,
    legal_detail, legal_export, legal_register, parse_detail_id,
};
use erpx_legal_server::public::trust_http::{
    LegalTrustCommandReply, LegalTrustHttpBackend, LegalTrustHttpCommandRequest,
    LegalTrustHttpFuture, LegalTrustHttpTarget, LegalTrustIdentityBridge, authorize_trust_actor,
    execute_legal_trust_command_with_owner_bridge, parse_trust_command,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, RecordId,
    IdentifierSource, TimestampMillis, UserId,
};
use erpx_records_server::public::employee_request_save::{SaveEmployeeRequestInput, SaveItem};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandJson, PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput,
    WorkflowRequest,
};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use erpx_files_server::public::canonical_original::{
    CanonicalOriginalFacts, LegalOriginalMediaType, LegalOriginalQuery, ORIGINAL_LIMIT,
    OriginalReadActor, PgCanonicalOriginalReader, PgOriginalReadPolicy,
};
use erpx_identity_access_server::public::effective_authority::{
    QueuedWorkBinding, WorkPermissionRequirement,
};
use erpx_legal_server::public::legal_gate::{
    LegalDocumentDownloadHttpBackend, LegalDocumentDownloadHttpFuture,
    LegalDocumentDownloadHttpRequest, LegalDownload, LegalDownloadBytesFuture, LegalDownloadFuture,
    LegalDownloadOriginalPort, LegalDownloadPorts, LegalDownloadProviderPort, LegalDownloadSource,
    LegalReleaseCommandKind, LegalReleaseFuture, LegalReleaseHttpBackend, LegalReleaseHttpFuture,
    LegalReleaseHttpRequest, LegalReleasePorts, PgLegalDownload, attachment_link_required,
    download_legal_document, review_legal_release, revoke_legal_release, submit_legal_release,
    LegalSubmissionDownload, LegalSubmissionDownloadBytesFuture, LegalSubmissionDownloadFuture,
    LegalSubmissionDownloadHttpBackend, LegalSubmissionDownloadHttpFuture,
    LegalSubmissionDownloadHttpRequest, LegalSubmissionDownloadOriginalPort,
    LegalSubmissionDownloadPorts, LegalSubmissionDownloadSource, PgLegalSubmissionDownload,
    download_legal_submission, submission_attachment_link_required,
};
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

fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_COMMAND_UNAVAILABLE",
        "Native Legal commands are not enabled yet.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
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
    store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
}

impl<C: Clock + Send + Sync + 'static> LegalService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        clock: Arc<C>,
        store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            store,
        }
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

    pub async fn export<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
        format: Option<String>,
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
                    let format = format.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.export")?;
                        let actor = legal_actor(current, &holding_slug)?;
                        let mut ports = PgLegalRecords::new(connection, None, None);
                        let data = legal_export(&mut ports, &actor, &id, format.as_deref()).await?;
                        Ok(LegalHttpReadReply::Export(Box::new(LegalExportReply {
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
                self.input(input),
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
                        let purchase_controls: Arc<dyn LegalPurchaseControlsPort> =
                            Arc::new(LegalPurchaseControls { now: clock.now() });
                        let runtime_health_feature_predicate: String =
                            erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
                                "runtime_legal_settings.company_id",
                                "legal",
                            );
                        let mut ports = PgLegalAuxiliaryReads::new(connection)
                            .with_purchase_controls(purchase_controls)
                            .with_runtime_health_feature_predicate(
                                runtime_health_feature_predicate,
                            );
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
    let object = body
        .as_object()
        .ok_or_else(|| invalid_finance("LEGAL_ACTION_REQUIRED", "Choose a current Legal action."))?;
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_finance("LEGAL_RECORD_REQUIRED", "Choose a current Legal record."))?;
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
        .ok_or_else(|| {
            invalid_finance(
                "LEGAL_FINANCE_COST",
                "Enter a bounded estimated cost.",
            )
        })?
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
        let mut ledger = PgCommandLedger::new(
            company.clone(),
            connection,
            &mut authority,
            clock,
            &mut ids,
        );
        if let Some(prior) = ledger.replay(&outer, &mut noop).await? {
            return serde_json::from_str(prior.result.as_str()).map_err(|_| unavailable().into());
        }
    }
    if source.item.kind != "counsel" || source.item.version != x.expected_version {
        return Err(invalid_finance(
            "LEGAL_FINANCE_STALE",
            "Choose the current counsel record.",
        )
        .into());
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
        let mut ledger = PgCommandLedger::new(
            company.clone(),
            connection,
            &mut authority,
            clock,
            &mut ids,
        );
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
    branch: Option<erpx_platform_shared_server::public::RecordId>,
    department: Option<erpx_platform_shared_server::public::RecordId>,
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
                            branch: workspace.branch_id.clone(),
                            department: workspace.department_id.clone(),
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
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> LegalRetentionBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            configuration,
            clock,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> LegalRetentionHttpBackend for LegalRetentionBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalRetentionHttpSessionRequest<'a>,
    ) -> LegalRetentionActorFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = HoldingWorkspaceRequest {
                company_id: self.configuration.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let holding = self.configuration.holding.clone();
            let company = self.configuration.company.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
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

pub struct LegalOperationsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: LegalConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> LegalOperationsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: LegalConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            configuration,
            clock,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> LegalOperationsHttpBackend for LegalOperationsBackend<C> {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalOperationsHttpSessionRequest<'a>,
    ) -> LegalOperationsActorFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = HoldingWorkspaceRequest {
                company_id: self.configuration.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let holding = self.configuration.holding.clone();
            let company = self.configuration.company.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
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
        })
    }

    fn command<'a>(
        &'a self,
        request: LegalOperationsHttpCommandRequest<'a>,
    ) -> LegalOperationsHttpFuture<'a> {
        Box::pin(async move {
            // The write-composing four take the real Holding slug from the
            // validated target, never the actor Holding id.
            let result = match request.action {
                LegalOperationsAction::ImportCommit
                | LegalOperationsAction::TemplateApply
                | LegalOperationsAction::RequestConvert
                | LegalOperationsAction::RevisionCreate => {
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
                LegalOperationsAction::ViewSave | LegalOperationsAction::ImportPreview => {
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
            };
            result.map_err(legal_operations_business_error)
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

impl<C: Clock + Send + Sync + 'static> LegalTrustHttpBackend for LegalBackend<C> {
    fn command<'a>(
        &'a self,
        request: LegalTrustHttpCommandRequest<'a>,
    ) -> LegalTrustHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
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
            let (proof, selection) = self.context(request.headers)?;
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
            let (proof, selection) = self.context(request.headers)?;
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
                LegalHttpRead::Export { id, format } => self
                    .service
                    .export(request.host, proof, move || Ok(selection), id, format)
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
            let (proof, selection) = self.context(request.headers)?;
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

/// One release command transported from the HTTP backend into the service.
#[derive(Clone)]
pub struct LegalReleaseServiceCommand {
    pub kind: LegalReleaseCommandKind,
    pub id: Option<String>,
    pub raw: Value,
    pub key: CommandKey,
}

/// Session actor translated to the platform release owner\'s actor facts.
/// `company_scope` follows the PDA business-readiness precedent (selected
/// branch/department absent); the Legal application additionally requires
/// the Company workspace through `release_acceptance_authority`.
fn legal_release_actor(
    actor: &LegalAuxiliaryActor,
) -> erpx_platform_administration_server::public::native_release_acceptance_write::ReleaseAcceptanceActor
{
    erpx_platform_administration_server::public::native_release_acceptance_write::ReleaseAcceptanceActor {
        company_id: actor.company_id.as_str().to_owned(),
        user_id: actor.user_id.as_str().to_owned(),
        assignment_id: actor.assignment_id.as_str().to_owned(),
        company_scope: actor.company_scoped(),
        permissions: actor.permissions.clone(),
        software_version: crate::finance_production_release::current_software_version(),
    }
}

/// Connection-bound forwards to the platform release owner. The by-id scope
/// read is the only Legal-local statement; every write executes the
/// platform owner\'s registered statements and receipt on this transaction.
struct LegalReleasePgConnection<'c> {
    connection: &'c mut PgConnection,
}

impl LegalReleasePorts for LegalReleasePgConnection<'_> {
    fn scoped_release<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        release_id: &'a str,
    ) -> LegalReleaseFuture<'a, Option<String>> {
        Box::pin(async move {
            let scope = sqlx::query_scalar::<_, String>(
                "SELECT scope_version FROM company_release_acceptances \
                 WHERE company_id=$1 AND id=$2 ORDER BY created_at DESC,id DESC LIMIT 1",
            )
            .bind(actor.company_id.as_str())
            .bind(release_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(scope)
        })
    }

    fn submit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        raw: &'a Value,
        key: &'a str,
        new_release_id: &'a str,
        now: i64,
    ) -> LegalReleaseFuture<'a, Value> {
        Box::pin(async move {
            let actor = legal_release_actor(actor);
            let mut ports =
                erpx_platform_administration_server::public::native_release_acceptance_write::PgReleaseAcceptanceWrite::new(
                    self.connection,
                );
            erpx_platform_administration_server::public::native_release_acceptance_write::submit_release_acceptance(
                &mut ports, &actor, raw, key, new_release_id, now,
            )
            .await
            .map_err(PgTransactionError::Business)
        })
    }

    fn review<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        release_id: &'a str,
        raw: &'a Value,
        key: &'a str,
        now: i64,
    ) -> LegalReleaseFuture<'a, Value> {
        Box::pin(async move {
            let actor = legal_release_actor(actor);
            let mut ports =
                erpx_platform_administration_server::public::native_release_acceptance_write::PgReleaseAcceptanceWrite::new(
                    self.connection,
                );
            erpx_platform_administration_server::public::native_release_acceptance_write::review_release_acceptance(
                &mut ports, &actor, release_id, raw, key, now,
            )
            .await
            .map_err(PgTransactionError::Business)
        })
    }

    fn revoke<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        release_id: &'a str,
        raw: &'a Value,
        key: &'a str,
        now: i64,
    ) -> LegalReleaseFuture<'a, Value> {
        Box::pin(async move {
            let actor = legal_release_actor(actor);
            let mut ports =
                erpx_platform_administration_server::public::native_release_acceptance_write::PgReleaseAcceptanceWrite::new(
                    self.connection,
                );
            erpx_platform_administration_server::public::native_release_acceptance_write::revoke_release_acceptance(
                &mut ports, &actor, release_id, raw, key, now,
            )
            .await
            .map_err(PgTransactionError::Business)
        })
    }
}

/// Mirror of the worker bridge selection-revision actor (legal_owner_bridge).
fn legal_download_original_actor(
    current: &AuthorizedWorkContext,
) -> Result<OriginalReadActor, BusinessError> {
    Ok(OriginalReadActor {
        holding_id: current.holding_id().clone(),
        company_id: current.selection().workspace().company_id.clone(),
        user_id: current.user_id().clone(),
        selection_revision: QueuedWorkBinding::from_current(current)
            .to_json()
            .map(|value| {
                use sha2::{Digest, Sha256};
                hex::encode(Sha256::digest(value))
            })?,
    })
}

/// Canonical-original policy for one already-authorized download source.
/// The Legal source query in the same transaction enforced visibility and
/// `legal.export`; this policy re-checks the session identity and binds the
/// Files facts to that exact source before any byte is read.
struct LegalDownloadOriginalPolicy<'c> {
    current: &'c AuthorizedWorkContext,
    holding_id: HoldingId,
    company_id: CompanyId,
    source: LegalDownloadSource,
}

impl PgOriginalReadPolicy for LegalDownloadOriginalPolicy<'_> {
    async fn prepare(
        &mut self,
        _connection: &mut PgConnection,
        actor: &OriginalReadActor,
        _query: &LegalOriginalQuery,
    ) -> Result<(), Error> {
        if actor != &legal_download_original_actor(self.current)?
            || actor.holding_id != self.holding_id
            || actor.company_id != self.company_id
        {
            return Err(scope().into());
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        _connection: &mut PgConnection,
        actor: &OriginalReadActor,
        query: &LegalOriginalQuery,
        facts: &CanonicalOriginalFacts,
    ) -> Result<String, Error> {
        if actor != &legal_download_original_actor(self.current)? {
            return Err(scope().into());
        }
        self.current.require_permission("legal.export")?;
        let source = &self.source;
        if source.attachment_link_id.as_deref() != Some(query.link_id.as_str())
            || source.attachment_source_id.as_deref() != Some(facts.source_id.as_str())
            || source.checksum != query.expected_checksum_sha256
            || source.media_type != query.expected_media_type.as_mime()
            || source.bytes != facts.bytes
            || facts.source_owner_type != "legal_item"
            || facts.source_owner_id != query.item_id.as_str()
            || facts.source_purpose != "legal_document"
        {
            return Err(scope().into());
        }
        Ok(actor.selection_revision.clone())
    }
}

/// Canonical-original policy for one already-authorized submission source.
/// The Legal source query in the same transaction enforced visibility and
/// `legal.export`; this policy re-checks the session identity and binds the
/// Files facts to that exact source before any byte is read. Portal
/// submissions bind their link under `legal_portal_submission` with the
/// upload id as binding_id (the query's document_id slot).
struct LegalSubmissionDownloadOriginalPolicy<'c> {
    current: &'c AuthorizedWorkContext,
    holding_id: HoldingId,
    company_id: CompanyId,
    source: LegalSubmissionDownloadSource,
}

impl PgOriginalReadPolicy for LegalSubmissionDownloadOriginalPolicy<'_> {
    async fn prepare(
        &mut self,
        _connection: &mut PgConnection,
        actor: &OriginalReadActor,
        _query: &LegalOriginalQuery,
    ) -> Result<(), Error> {
        if actor != &legal_download_original_actor(self.current)?
            || actor.holding_id != self.holding_id
            || actor.company_id != self.company_id
        {
            return Err(scope().into());
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        _connection: &mut PgConnection,
        actor: &OriginalReadActor,
        query: &LegalOriginalQuery,
        facts: &CanonicalOriginalFacts,
    ) -> Result<String, Error> {
        if actor != &legal_download_original_actor(self.current)? {
            return Err(scope().into());
        }
        self.current.require_permission("legal.export")?;
        let source = &self.source;
        if source.attachment_link_id.as_deref() != Some(query.link_id.as_str())
            || source.attachment_source_id.as_deref() != Some(facts.source_id.as_str())
            || source.checksum != query.expected_checksum_sha256
            || source.media_type != query.expected_media_type.as_mime()
            || source.bytes != facts.bytes
            || facts.source_owner_type != "legal_item"
            || facts.source_owner_id != query.item_id.as_str()
            || facts.source_purpose != "legal_portal_submission"
        {
            return Err(scope().into());
        }
        Ok(actor.selection_revision.clone())
    }
}

/// One transaction object for both download port traits: the Legal owner
/// Postgres source/event reads plus the Files canonical-original bytes.
/// Methods run sequentially inside the download use case, so a single
/// connection borrow serves every call.
struct LegalDownloadPgConnection<'c, C> {
    ports: PgLegalDownload<'c>,
    current: &'c AuthorizedWorkContext,
    holding_id: HoldingId,
    company_id: CompanyId,
    store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync> LegalDownloadPorts for LegalDownloadPgConnection<'_, C> {
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalDownloadFuture<'a, Option<LegalDownloadSource>> {
        self.ports.source(actor, id)
    }

    fn record_export<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalDownloadSource,
        format: Option<&'a str>,
        now: i64,
    ) -> LegalDownloadFuture<'a, ()> {
        self.ports.record_export(actor, source, format, now)
    }
}

impl<C: Clock + Send + Sync> LegalDownloadOriginalPort for LegalDownloadPgConnection<'_, C> {
    fn original<'a>(
        &'a mut self,
        _actor: &'a LegalRecordsActor,
        source: &'a LegalDownloadSource,
    ) -> LegalDownloadBytesFuture<'a> {
        Box::pin(async move {
            let store = self.store.as_ref().ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_STORAGE_UNAVAILABLE",
                    "Document storage is unavailable.",
                )
            })?;
            let link_id = source
                .attachment_link_id
                .clone()
                .ok_or_else(attachment_link_required)?;
            let actor = legal_download_original_actor(self.current)?;
            let query = LegalOriginalQuery {
                holding_id: self.holding_id.clone(),
                company_id: self.company_id.clone(),
                item_id: RecordId::new(source.item_id.clone())?,
                document_id: RecordId::new(source.id.clone())?,
                link_id: RecordId::new(link_id)?,
                expected_checksum_sha256: source.checksum.clone(),
                expected_media_type: LegalOriginalMediaType::try_from(source.media_type.as_str())?,
                max_bytes: ORIGINAL_LIMIT,
            };
            let mut policy = LegalDownloadOriginalPolicy {
                current: self.current,
                holding_id: self.holding_id.clone(),
                company_id: self.company_id.clone(),
                source: source.clone(),
            };
            let mut ids = crate::legal_owner_bridge::LegalWorkerIdentifiers;
            let read = PgCanonicalOriginalReader::new(
                self.holding_id.clone(),
                self.company_id.clone(),
                self.ports.connection_mut(),
                &mut policy,
                store.as_ref(),
                self.clock.as_ref(),
                &mut ids,
            )
            .read(&actor, &query)
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_DOCUMENT_UNAVAILABLE",
                    "The original document is unavailable.",
                ),
            })?;
            Ok(read.bytes)
        })
    }
}

/// One transaction object for both submission port traits: the Legal owner
/// Postgres source/event reads plus the Files canonical-original bytes.
/// Methods run sequentially inside the submission use case, so a single
/// connection borrow serves every call.
struct LegalSubmissionDownloadPgConnection<'c, C> {
    ports: PgLegalSubmissionDownload<'c>,
    current: &'c AuthorizedWorkContext,
    holding_id: HoldingId,
    company_id: CompanyId,
    store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync> LegalSubmissionDownloadPorts for LegalSubmissionDownloadPgConnection<'_, C> {
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalSubmissionDownloadFuture<'a, Option<LegalSubmissionDownloadSource>> {
        self.ports.source(actor, id)
    }

    fn require_enabled<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
    ) -> LegalSubmissionDownloadFuture<'a, ()> {
        self.ports.require_enabled(actor)
    }

    fn record_submission_read<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalSubmissionDownloadSource,
        now: i64,
    ) -> LegalSubmissionDownloadFuture<'a, ()> {
        self.ports.record_submission_read(actor, source, now)
    }
}

impl<C: Clock + Send + Sync> LegalSubmissionDownloadOriginalPort for LegalSubmissionDownloadPgConnection<'_, C> {
    fn original<'a>(
        &'a mut self,
        _actor: &'a LegalRecordsActor,
        source: &'a LegalSubmissionDownloadSource,
    ) -> LegalSubmissionDownloadBytesFuture<'a> {
        Box::pin(async move {
            let store = self.store.as_ref().ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_STORAGE_UNAVAILABLE",
                    "Submission storage is unavailable.",
                )
            })?;
            let link_id = source
                .attachment_link_id
                .clone()
                .ok_or_else(submission_attachment_link_required)?;
            let actor = legal_download_original_actor(self.current)?;
            let query = LegalOriginalQuery {
                holding_id: self.holding_id.clone(),
                company_id: self.company_id.clone(),
                item_id: RecordId::new(source.item_id.clone())?,
                // The upload id is the legal_portal_submission binding_id.
                document_id: RecordId::new(source.id.clone())?,
                link_id: RecordId::new(link_id)?,
                expected_checksum_sha256: source.checksum.clone(),
                expected_media_type: LegalOriginalMediaType::try_from(source.media_type.as_str())?,
                max_bytes: ORIGINAL_LIMIT,
            };
            let mut policy = LegalSubmissionDownloadOriginalPolicy {
                current: self.current,
                holding_id: self.holding_id.clone(),
                company_id: self.company_id.clone(),
                source: source.clone(),
            };
            let mut ids = crate::legal_owner_bridge::LegalWorkerIdentifiers;
            let read = PgCanonicalOriginalReader::new(
                self.holding_id.clone(),
                self.company_id.clone(),
                self.ports.connection_mut(),
                &mut policy,
                store.as_ref(),
                self.clock.as_ref(),
                &mut ids,
            )
            .read(&actor, &query)
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_SUBMISSION_UNAVAILABLE",
                    "The original submission is unavailable.",
                ),
            })?;
            Ok(read.bytes)
        })
    }
}

/// Fail-closed stored-text provider until composition binds a generator.
struct LegalDownloadProviderUnavailable;

impl LegalDownloadProviderPort for LegalDownloadProviderUnavailable {
    fn docx<'a>(&'a self, _body: &'a str) -> LegalDownloadBytesFuture<'a> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_DOCUMENT_PROVIDER_UNAVAILABLE",
                "Document format conversion is unavailable.",
            ))
        })
    }

    fn pdf<'a>(&'a self, _body: &'a str) -> LegalDownloadBytesFuture<'a> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_DOCUMENT_PROVIDER_UNAVAILABLE",
                "Document format conversion is unavailable.",
            ))
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalService<C> {
    /// Release writes authorize inside the owner unit (SelectedAssignment),
    /// mirroring the PDA business-readiness backend; the Legal application
    /// and platform use case then require the exact reviewer permission.
    fn access_release() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::SelectedAssignment,
            module: Some("legal".into()),
            destination: "legal/release-acceptance".into(),
            api: true,
        }
    }

    pub async fn release_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: LegalReleaseServiceCommand,
    ) -> Result<Value, Error>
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
                Self::access_release(),
                LegalSources { records: false },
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
                            permissions: current.command_iam_metadata().permissions.clone(),
                        };
                        let mut ports = LegalReleasePgConnection { connection };
                        match command.kind {
                            LegalReleaseCommandKind::Submit => {
                                let new_release_id =
                                    format!("release-{}", uuid::Uuid::new_v4());
                                submit_legal_release(
                                    &mut ports,
                                    &actor,
                                    &command.raw,
                                    &command.key,
                                    &new_release_id,
                                    clock.as_ref(),
                                )
                                .await
                            }
                            LegalReleaseCommandKind::Review => {
                                let release_id = command.id.as_deref().ok_or_else(|| {
                                    Error::Business(
                                        erpx_platform_administration_server::public::native_release_acceptance_write::input_invalid(),
                                    )
                                })?;
                                review_legal_release(
                                    &mut ports,
                                    &actor,
                                    release_id,
                                    &command.raw,
                                    &command.key,
                                    clock.as_ref(),
                                )
                                .await
                            }
                            LegalReleaseCommandKind::Revoke => {
                                let release_id = command.id.as_deref().ok_or_else(|| {
                                    Error::Business(
                                        erpx_platform_administration_server::public::native_release_acceptance_write::input_invalid(),
                                    )
                                })?;
                                revoke_legal_release(
                                    &mut ports,
                                    &actor,
                                    release_id,
                                    &command.raw,
                                    &command.key,
                                    clock.as_ref(),
                                )
                                .await
                            }
                        }
                    })
                },
            )
            .await
    }

    pub async fn submission_download<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<LegalSubmissionDownload, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let slug = self.configuration.holding_slug.clone();
        let clock = self.clock.clone();
        let store = self.store.clone();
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
                    let slug = slug.clone();
                    let clock = clock.clone();
                    let store = store.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.export")?;
                        let actor = legal_actor(current, &slug)?;
                        let mut ports = LegalSubmissionDownloadPgConnection {
                            ports: PgLegalSubmissionDownload::new(connection),
                            current,
                            holding_id: holding.clone(),
                            company_id: company.clone(),
                            store,
                            clock: clock.clone(),
                        };
                        download_legal_submission(&mut ports, &actor, &id, clock.as_ref()).await
                    })
                },
            )
            .await
    }

    pub async fn document_download<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
        format: Option<String>,
    ) -> Result<LegalDownload, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let slug = self.configuration.holding_slug.clone();
        let clock = self.clock.clone();
        let store = self.store.clone();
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
                    let slug = slug.clone();
                    let clock = clock.clone();
                    let store = store.clone();
                    let id = id.clone();
                    let format = format.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("legal.export")?;
                        let actor = legal_actor(current, &slug)?;
                        let mut ports = LegalDownloadPgConnection {
                            ports: PgLegalDownload::new(connection),
                            current,
                            holding_id: holding.clone(),
                            company_id: company.clone(),
                            store,
                            clock: clock.clone(),
                        };
                        download_legal_document(
                            &mut ports,
                            &LegalDownloadProviderUnavailable,
                            &actor,
                            &id,
                            format.as_deref(),
                            clock.as_ref(),
                        )
                        .await
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> LegalBackend<C> {
    fn context_mutation(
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
                mutation: true,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> LegalReleaseHttpBackend for LegalBackend<C> {
    fn execute<'a>(&'a self, request: LegalReleaseHttpRequest<'a>) -> LegalReleaseHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context_mutation(request.headers)?;
            self.service
                .release_command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    LegalReleaseServiceCommand {
                        kind: request.kind,
                        id: request.id.map(str::to_owned),
                        raw: request.raw.clone(),
                        key: request.key.clone(),
                    },
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalSubmissionDownloadHttpBackend for LegalBackend<C> {
    fn download<'a>(
        &'a self,
        request: LegalSubmissionDownloadHttpRequest<'a>,
    ) -> LegalSubmissionDownloadHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .submission_download(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> LegalDocumentDownloadHttpBackend for LegalBackend<C> {
    fn download<'a>(
        &'a self,
        request: LegalDocumentDownloadHttpRequest<'a>,
    ) -> LegalDocumentDownloadHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .document_download(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.id.to_owned(),
                    request.format.clone(),
                )
                .await
                .map_err(business)
        })
    }
}
